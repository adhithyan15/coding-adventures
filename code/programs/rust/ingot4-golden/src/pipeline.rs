//! The gen / check pipeline, pure apart from the injected [`Store`].
//!
//! ```text
//!   Nib entries (G1..G7, G5e)
//!     <name>.hex --decode + canonical-form check--> image bytes --lock-step--> Run
//!        (committed INPUT, produced by nib-compiler;                            |
//!         its own test suite proves nib-compiler(<name>.nib) == <name>.hex)     |
//!                                              <name>.expect.json <-- rendered from Run
//!
//!   (every "--lock-step-->" is three models: simulator, gate level, netlist at W=8 and W=12)
//!
//!   Asm entry (U1)
//!     U1.asm --assemble--> image bytes --lock-step--> Run
//!        |                    |                         |
//!        |                  U1.hex  <--- text from the packager
//!        |                  U1.expect.json <--- rendered from Run
//!
//!   gen writes the generated files; check re-derives them and compares byte for byte.
//! ```
//!
//! Since LANG106 this program no longer compiles Nib: `nib-compiler` is a Route-A package
//! (it depends on `compiler-ir`) and the freeze gate forbids new dependents.  The fact
//! "`nib-compiler` turns each committed `G*.nib` into exactly the committed `G*.hex`" is
//! pinned by `nib-compiler`'s own tests; here the `.hex` is a *committed input*, and the
//! `.nib` is only the human-readable source it came from (this program never reads it).
//!
//! Every program is run through `cpu-lockstep` with *three* oracles (the behavioural
//! `intel4004-simulator`, the gate-level `intel4004-gatelevel` and the Ingot-4 netlist
//! on the HNL simulator, from `ingot4-oracles`), once with the netlist at PC width 8
//! (Tiny Tapeout) and once at 12 (architectural), under the one shared step bound
//! [`STEP_BOUND`].  Agreement alone is not enough (oracles can share a bug), so the
//! final state is also compared with the table in
//! [`crate::corpus`]: the recorded expectation from PF46 section 10.3 (measured
//! 2026-12-07 on `intel4004-simulator`; it guards against drift, it is not
//! independent evidence of correctness).

use crate::corpus::{Golden, Kind, CORPUS};
use crate::error::GoldenError;
use crate::store::Store;
use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{
    run_lockstep, ExtFieldSet, Oracle, Run, Termination, Verdict, MAX_PROGRAM_BYTES, MAX_STEP_BOUND,
};
use ingot4_oracles::NetlistOracle;

/// The PC widths the netlist runs at: 8 (Tiny Tapeout) and 12 (architectural).
pub const NETLIST_WIDTHS: [usize; 2] = [8, 12];

/// The single step bound used for every golden run (the longest program is 180
/// steps; this is generous but far below the harness's hard cap).
pub const STEP_BOUND: u64 = 10_000;
const _: () = assert!(STEP_BOUND <= MAX_STEP_BOUND);

/// An image and its Intel HEX text.
pub struct Compiled {
    /// Raw 4004 binary.
    pub bytes: Vec<u8>,
    /// Intel HEX text: for an assembled entry, exactly as the packager emits it; for a Nib
    /// entry, the committed input text (already proved canonical).
    pub hex: String,
}

/// A caught panic payload as a short message.  The default panic hook has
/// already printed the panic to stderr; that is noise, not a hole (stderr only,
/// no state is corrupted: the callee's data is dropped with its stack frame).
///
/// `payload` must be the payload itself (`&*boxed`), not `&boxed`: a
/// `&Box<dyn Any>` also coerces to `&dyn Any`, but then the `Any` is the *box*,
/// both downcasts fail, and every panic reads "unknown panic".  A test pins the
/// real message through.
fn panic_text(who: &str, payload: &(dyn std::any::Any + Send)) -> String {
    let text = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("unknown panic");
    format!("{who} panicked: {text}")
}

/// The longest compile message kept, in characters, after escaping (a cut
/// message also gets the 14-character `...[truncated]` marker).
const MAX_MESSAGE_CHARS: usize = 300;

/// Make compiler text safe to print (CWE-150, CWE-117).
///
/// Compiler and assembler messages echo the source, and the source is
/// hostile input.  Printed raw, an `ESC [2J` in `U1.asm` would clear the
/// terminal of whoever runs `check`, a U+202E would reorder a CI log line, and
/// a U+2028 would forge a new line in web log viewers.
///
/// ## Why a whitelist
///
/// The messages are diagnostics about ASCII assembly and Nib source, so
/// nothing outside printable ASCII is needed to read them.  A blacklist of
/// "dangerous" characters keeps missing some (U+2028, U+061C, U+2060, U+00AD,
/// tag characters, variation selectors were all found by review), so the rule
/// is the reverse: a space or a visible ASCII character passes; *every* other
/// character becomes its `\u{..}` (or `\n`, `\t`) escape.  The result is cut
/// to [`MAX_MESSAGE_CHARS`] and, if cut, ends in `...[truncated]`.
///
/// | input            | output             |
/// |------------------|--------------------|
/// | `P200 ESC[2J`    | `P200 \u{1b}[2J`   |
/// | `a<LF>b`         | `a\nb`             |
/// | `x U+2028 y`     | `x \u{2028} y`     |
/// | `café`           | `caf\u{e9}`        |
pub fn printable(text: &str) -> String {
    let mut out = String::new();
    let mut cut = false;
    for c in text.chars() {
        if c == ' ' || c.is_ascii_graphic() {
            out.push(c);
        } else {
            out.extend(c.escape_default());
        }
        if out.len() > MAX_MESSAGE_CHARS {
            cut = true;
            break;
        }
    }
    if cut {
        // Everything in `out` is ASCII, so byte length is character count.
        out.truncate(MAX_MESSAGE_CHARS);
        out.push_str("...[truncated]");
    }
    out
}

/// Turn an entry's input text into its image: assemble `U1.asm`, or decode and vet the
/// committed `<name>.hex` of a Nib entry.
pub fn compile(g: &Golden, text: &str) -> Result<Compiled, GoldenError> {
    let fail = |message: String| GoldenError::Compile {
        name: g.name.to_string(),
        message: printable(&message),
    };
    let (bytes, hex) = match g.kind {
        Kind::Nib => return image_from_hex(g, text),
        Kind::Asm => {
            // `intel-4004-assembler` (not ours to edit) can panic on hostile text:
            // a `u8` overflow in `2 * parse_pair` (`SRC P200`) and a slice by the
            // upper-cased length (`ŉ`, `ΐ`).  A hostile source must still end in a clean
            // `Err`, so the call is caught here.
            let outcome = std::panic::catch_unwind(|| intel_4004_assembler::assemble(text));
            let bytes = match outcome {
                Ok(result) => result.map_err(|e| fail(e.to_string()))?,
                Err(payload) => return Err(fail(panic_text("intel-4004-assembler", &*payload))),
            };
            let hex = intel_4004_packager::encode_hex(&bytes, 0).map_err(fail)?;
            (bytes, hex)
        }
    };
    check_image_len(g, bytes.len())?;
    Ok(Compiled { bytes, hex })
}

fn check_image_len(g: &Golden, len: usize) -> Result<(), GoldenError> {
    if len == 0 || len > MAX_PROGRAM_BYTES {
        return Err(GoldenError::BadImage {
            name: g.name.to_string(),
            len,
        });
    }
    Ok(())
}

/// Decode a committed Nib image and require it to be in canonical form.
///
/// The `.hex` text is hostile input (anyone can commit anything), so:
///
/// * a decode error, or a panic inside the decoder, becomes [`GoldenError::BadHex`] with a
///   [`printable`] message;
/// * the image must start at origin 0 (the 4004 reset vector);
/// * the image must be non-empty and at most [`MAX_PROGRAM_BYTES`];
/// * re-encoding the bytes with the packager must reproduce the text byte for byte.  That
///   one comparison also rejects gaps (the decoder zero-fills them, so the re-encoding is
///   longer), duplicated or overlapping records, lower-case digits, CRLF line endings,
///   trailing junk and stray blank lines.  A non-canonical file is an error here, never
///   silently rewritten: `gen` must not hide a damaged input.
fn image_from_hex(g: &Golden, text: &str) -> Result<Compiled, GoldenError> {
    let file = format!("{}.hex", g.name);
    let bad = |message: String| GoldenError::BadHex {
        file: file.clone(),
        message: printable(&message),
    };
    let outcome = std::panic::catch_unwind(|| intel_4004_packager::decode_hex(text));
    let decoded = match outcome {
        Ok(result) => result.map_err(&bad)?,
        Err(payload) => return Err(bad(panic_text("intel-4004-packager", &*payload))),
    };
    if decoded.origin != 0 {
        return Err(bad(format!("origin is {}, expected 0", decoded.origin)));
    }
    check_image_len(g, decoded.binary.len())?;
    let canonical = intel_4004_packager::encode_hex(&decoded.binary, 0).map_err(&bad)?;
    if canonical != text {
        return Err(GoldenError::Drift {
            detail: format!(
                "not canonical Intel HEX ({})",
                first_difference(text.as_bytes(), canonical.as_bytes())
            ),
            file,
        });
    }
    Ok(Compiled {
        bytes: decoded.binary,
        hex: canonical,
    })
}

/// Run an image on all three oracles in lock step, at both netlist widths, and
/// require agreement at every instruction, a halt, and no undefined behaviour.
///
/// For each width in [`NETLIST_WIDTHS`] the simulator, the gate-level model and the
/// netlist run together; the run must agree at *every instruction* (the runner
/// compares the PF46 section 10.1 tuple after each one, and the final PC), must halt
/// within [`STEP_BOUND`], and the netlist must report no PF46d section 10.2
/// undefined behaviour (an out-of-subset opcode, a PC that wrapped or a jump target
/// that was truncated).  The two widths must also agree with each other.  The
/// `Run` returned is the width-8 one.
///
/// Fail-closed: a program that does not fit the 256-byte W=8 address space is a
/// [`GoldenError::Lockstep`] (the netlist refuses to load it), not a silent skip.
pub fn run_all(name: &str, image: &[u8]) -> Result<Run, GoldenError> {
    let wrap = |error| GoldenError::Lockstep {
        name: name.to_string(),
        error,
    };
    let mut first: Option<Run> = None;
    for width in NETLIST_WIDTHS {
        let mut sim = SimulatorOracle::new();
        let mut gate = GateLevelOracle::new();
        let mut net = NetlistOracle::new(width).map_err(|e| GoldenError::Netlist {
            name: name.to_string(),
            width,
            message: printable(&e.0),
        })?;
        let verdict = run_lockstep(
            &mut [&mut sim as &mut dyn Oracle, &mut gate, &mut net],
            image,
            STEP_BOUND,
        )
        .map_err(wrap)?;
        let run = match verdict {
            Verdict::Agree(run) => run,
            d @ Verdict::Diverged(_) => return Err(wrap(d.into_agreement().unwrap_err())),
        };
        // The two 4004 oracles model RAM, ports and selectors (the netlist has none):
        // agreement means nothing about those unless they were compared at every row.
        run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
            .map_err(wrap)?;
        if run.termination == Termination::BoundReached {
            return Err(GoldenError::NotHalted {
                name: name.to_string(),
                steps: run.steps,
            });
        }
        if let Some(event) = net.undefined().first() {
            return Err(GoldenError::Undefined {
                name: name.to_string(),
                width,
                detail: format!("{event:?}"),
            });
        }
        match &first {
            None => first = Some(run),
            Some(earlier)
                if earlier.steps == run.steps && earlier.final_state == run.final_state => {}
            Some(earlier) => {
                return Err(GoldenError::StateMismatch {
                    name: name.to_string(),
                    detail: format!(
                        "W={width} ends after {} steps in {:?}, W=8 after {} steps in {:?}",
                        run.steps, run.final_state, earlier.steps, earlier.final_state
                    ),
                })
            }
        }
    }
    // NETLIST_WIDTHS is non-empty, so a run was recorded.
    first.ok_or_else(|| GoldenError::Usage("no netlist width configured".to_string()))
}

/// Compare a run with the recorded PF46 section 10.3 expectation.
pub fn verify_final(g: &Golden, image_len: usize, run: &Run) -> Result<(), GoldenError> {
    let mismatch = |detail: String| GoldenError::StateMismatch {
        name: g.name.to_string(),
        detail,
    };
    if image_len != g.bytes {
        return Err(mismatch(format!(
            "image is {image_len} bytes, PF46 section 10.3 records {}",
            g.bytes
        )));
    }
    if run.steps != g.steps {
        return Err(mismatch(format!(
            "{} steps, PF46 section 10.3 records {}",
            run.steps, g.steps
        )));
    }
    let s = &run.final_state;
    if s.acc != 0 || s.carry || !s.halted {
        return Err(mismatch(format!(
            "ACC={} CY={} halted={}, PF46 section 10.3 records ACC=0 CY=0 halted",
            s.acc,
            u8::from(s.carry),
            s.halted
        )));
    }
    if s.regs != g.expected_registers() {
        return Err(mismatch(format!(
            "registers {:?}, PF46 section 10.3 records {:?}",
            s.regs,
            g.expected_registers()
        )));
    }
    Ok(())
}

fn hex_string(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Render `<name>.expect.json`.  Hand-written so there is no third-party
/// dependency, and fully deterministic (fixed key order, fixed layout).
pub fn expect_json(g: &Golden, image: &[u8], run: &Run) -> String {
    let s = &run.final_state;
    let regs: Vec<String> = s.regs.iter().map(u8::to_string).collect();
    format!(
        "{{\n  \"name\": \"{}\",\n  \"bytes\": {},\n  \"steps\": {},\n  \"halted\": {},\n  \
         \"acc\": {},\n  \"carry\": {},\n  \"pc\": {},\n  \"registers\": [{}],\n  \
         \"image\": \"{}\"\n}}\n",
        g.name,
        image.len(),
        run.steps,
        s.halted,
        s.acc,
        u8::from(s.carry),
        s.pc,
        regs.join(", "),
        hex_string(image)
    )
}

/// Read the entry's input file: `<name>.asm` for U1, the committed `<name>.hex` for Nib.
fn read_input(store: &dyn Store, g: &Golden) -> Result<String, GoldenError> {
    let file = format!("{}.{}", g.name, g.kind.extension());
    let raw = store
        .read(&file)?
        .ok_or(GoldenError::Missing(file.clone()))?;
    String::from_utf8(raw).map_err(|_| GoldenError::NotUtf8(file))
}

/// Everything derived from one input.
struct Built {
    /// The `.hex` text `gen` must write and `check` must find: `Some` only for an assembled
    /// entry.  A Nib entry's `.hex` is an input and is never regenerated.
    hex: Option<String>,
    json: String,
    steps: u64,
}

fn build_one(store: &dyn Store, g: &Golden) -> Result<Built, GoldenError> {
    let input = read_input(store, g)?;
    let compiled = compile(g, &input)?;
    let run = run_all(g.name, &compiled.bytes)?;
    verify_final(g, compiled.bytes.len(), &run)?;
    Ok(Built {
        json: expect_json(g, &compiled.bytes, &run),
        hex: (g.kind == Kind::Asm).then_some(compiled.hex),
        steps: run.steps,
    })
}

/// `gen`: build every program and write `<name>.expect.json` (and `U1.hex`, the one
/// generated `.hex`).  Nib `.hex` files are inputs and are never written.
///
/// Two phases.  First every output is built and verified in memory: if any
/// program fails to build, disagree or match the table, nothing is written.
/// Then [`Store::write_all`] stages every file and renames each over its
/// target.  Each rename is atomic; the *set* is not (an I/O failure part-way
/// can leave some files new and some old), which `write_all` reports.
pub fn generate(store: &mut dyn Store) -> Result<Vec<String>, GoldenError> {
    let mut built = Vec::new();
    for g in &CORPUS {
        built.push((g, build_one(store, g)?));
    }
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (g, b) in built {
        if let Some(hex) = b.hex {
            files.push((format!("{}.hex", g.name), hex.into_bytes()));
        }
        files.push((format!("{}.expect.json", g.name), b.json.into_bytes()));
    }
    store.write_all(&files)?;
    Ok(files.into_iter().map(|(name, _)| name).collect())
}

/// One line of the `check` report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckLine {
    /// Program id.
    pub name: String,
    /// Image length.
    pub bytes: usize,
    /// Steps retired.
    pub steps: u64,
}

fn first_difference(a: &[u8], b: &[u8]) -> String {
    match a.iter().zip(b).position(|(x, y)| x != y) {
        Some(i) => format!("first difference at byte {i}"),
        None => format!("committed {} bytes, regenerated {} bytes", a.len(), b.len()),
    }
}

fn compare_file(store: &dyn Store, file: String, expected: &str) -> Result<(), GoldenError> {
    let committed = store
        .read(&file)?
        .ok_or(GoldenError::Missing(file.clone()))?;
    if committed == expected.as_bytes() {
        Ok(())
    } else {
        Err(GoldenError::Drift {
            detail: first_difference(&committed, expected.as_bytes()),
            file,
        })
    }
}

/// `check`: rebuild everything (and vet every Nib `.hex` input) and fail on the first drift or disagreement.
pub fn check(store: &dyn Store) -> Result<Vec<CheckLine>, GoldenError> {
    let mut lines = Vec::new();
    for g in &CORPUS {
        let b = build_one(store, g)?;
        // A Nib `.hex` is an input, vetted for canonical form while it was loaded; only the
        // assembled U1 has a generated `.hex` to compare.
        if let Some(hex) = &b.hex {
            compare_file(store, format!("{}.hex", g.name), hex)?;
        }
        compare_file(store, format!("{}.expect.json", g.name), &b.json)?;
        lines.push(CheckLine {
            name: g.name.to_string(),
            bytes: g.bytes,
            steps: b.steps,
        });
    }
    Ok(lines)
}
