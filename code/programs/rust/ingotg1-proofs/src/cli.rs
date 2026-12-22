//! # The command line: `gen` and `check`
//!
//! ```text
//! ingotg1-proofs gen   [--receipt <path>]     run the block claims (P1, P2, P6b), write the receipt
//! ingotg1-proofs check [--receipt <path>]     run every claim again, compare byte for byte
//! ingotg1-proofs gen-top   [--receipt <path>] the same for the whole-chip claims (P8, and the P3/P4 lane cuts,
//!                                             `receipts/top.txt`)
//! ingotg1-proofs check-top [--receipt <path>]
//! ingotg1-proofs gen-structure   [--receipt <path>]  P5s, the structure of P7 and P6d (structure.rs):
//!                                                    `receipts/structure.txt`, kinds structural and tested
//! ingotg1-proofs check-structure [--receipt <path>]
//! ingotg1-proofs gen-evidence   [--manifest <path>]  receipts -> evidence/hw-claims.json (evidence.rs)
//! ingotg1-proofs check-evidence [--manifest <path>]  regenerate from the receipts, compare byte for byte
//! ```
//!
//! The two evidence verbs read `receipts/blocks.txt` and `receipts/top.txt` and prove nothing
//! themselves: they translate what `check` and `check-top` establish into the claim rows the
//! release gate reads, and `check-evidence` fails when the committed manifest is not exactly
//! that translation of the committed receipts.
//!
//! The default receipt is `receipts/blocks.txt` for the block claims and `receipts/top.txt` for
//! the whole chip (relative to the working directory, which is the program directory in the
//! BUILD). Exit 0: every gate passed (and, for `check`, the committed receipt is current). Exit 1:
//! a finding (`HW01` to `HW10`, or an internal error of the engine; a netlist that a structural
//! check refuses is `HW10`). Exit 2: bad arguments or an unreadable, unwritable or oversized file.
//!
//! `check` never trusts the committed file: it regenerates the receipt in memory, which re-runs
//! the SAT miters, the DRAT checks, the enumerations and the controls, and then compares text.
//! The file is read as bytes (at most [`MAX_RECEIPT`]), so a truncated, padded or non-UTF-8
//! receipt is a refusal, never a panic. A path that is a symlink or not a regular file is
//! refused before it is opened, and the opened handle is checked to be a regular file again.
//! What this does not guarantee: a link swapped in between the check and the open by another
//! process is followed (without `libc`, and no `unsafe`, there is no `O_NOFOLLOW`); the handle
//! check and the size cap bound what such a swap can do, they do not prevent it.

use crate::{check_bytes, evidence, generate, Blocks, Receipt, Specs};
use hw_proof::{Failure, Generated};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// The receipt, relative to the program directory.
pub const DEFAULT_RECEIPT: &str = "receipts/blocks.txt";
/// The whole-chip receipt, relative to the program directory.
pub const TOP_RECEIPT: &str = "receipts/top.txt";
/// The largest receipt `check` will read: the real one is about 4 KiB.
pub const MAX_RECEIPT: u64 = 1 << 20;

/// What the command line asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// Run the claims and write the receipt.
    Gen(PathBuf),
    /// Run the claims and compare with the committed receipt.
    Check(PathBuf),
    /// Run the whole-chip claims and write their receipt.
    GenTop(PathBuf),
    /// Run the whole-chip claims and compare with the committed receipt.
    CheckTop(PathBuf),
    /// Translate the committed receipts into the claim manifest and write it.
    GenEvidence(PathBuf),
    /// Translate the committed receipts and compare with the committed manifest.
    CheckEvidence(PathBuf),
    /// Run P5s, the structure of P7 and P6d and write their record.
    GenStructure(PathBuf),
    /// Run them again and compare with the committed record.
    CheckStructure(PathBuf),
}

/// Parse the arguments after the program name; `None` is a usage error.
pub fn parse(args: &[String]) -> Option<Cmd> {
    let (verb, rest) = args.split_first()?;
    let (default, flag) = match verb.as_str() {
        "gen" | "check" => (DEFAULT_RECEIPT, "--receipt"),
        "gen-top" | "check-top" => (TOP_RECEIPT, "--receipt"),
        "gen-evidence" | "check-evidence" => (evidence::DEFAULT_MANIFEST, "--manifest"),
        "gen-structure" | "check-structure" => (crate::structure::STRUCTURE_RECEIPT, "--receipt"),
        _ => return None,
    };
    let path = match rest {
        [] => PathBuf::from(default),
        [f, p] if f == flag => PathBuf::from(p),
        _ => return None,
    };
    match verb.as_str() {
        "gen" => Some(Cmd::Gen(path)),
        "check" => Some(Cmd::Check(path)),
        "gen-top" => Some(Cmd::GenTop(path)),
        "check-top" => Some(Cmd::CheckTop(path)),
        "gen-evidence" => Some(Cmd::GenEvidence(path)),
        "gen-structure" => Some(Cmd::GenStructure(path)),
        "check-structure" => Some(Cmd::CheckStructure(path)),
        _ => Some(Cmd::CheckEvidence(path)),
    }
}

/// A receipt path: non-empty, at most 4096 bytes, no `..` component, no NUL.
pub fn validate_path(p: &Path) -> Result<(), String> {
    let s = p.as_os_str();
    if s.is_empty() || s.len() > 4096 {
        return Err("the receipt path must be 1 to 4096 bytes".to_string());
    }
    if p.to_string_lossy().contains('\0') {
        return Err("the receipt path must not contain a NUL".to_string());
    }
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("the receipt path must not contain ..".to_string());
    }
    Ok(())
}

/// A path as it appears in a message: lossy, escaped, at most 160 characters.
fn show(p: &Path) -> String {
    let t: String = p.to_string_lossy().chars().take(160).collect();
    format!("{}", t.escape_debug())
}

/// Read a receipt file: a regular file (not a symlink), at most [`MAX_RECEIPT`] bytes.
pub fn read_receipt(p: &Path) -> Result<Vec<u8>, String> {
    validate_path(p)?;
    let not_regular = || {
        format!(
            "the receipt {} must be a regular file, not a symlink or a directory",
            show(p)
        )
    };
    let meta = fs::symlink_metadata(p)
        .map_err(|e| format!("cannot stat the receipt {}: {}", show(p), e.kind()))?;
    if !meta.is_file() {
        return Err(not_regular());
    }
    let file = fs::File::open(p)
        .map_err(|e| format!("cannot open the receipt {}: {}", show(p), e.kind()))?;
    // The handle, not the name: whatever was opened must be a regular file.
    file.metadata()
        .is_ok_and(|m| m.is_file())
        .then_some(())
        .ok_or_else(not_regular)?;
    // Read one byte more than the cap: a file over it is refused without reading the rest.
    let mut bytes = Vec::new();
    file.take(MAX_RECEIPT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read the receipt {}: {}", show(p), e.kind()))?;
    if bytes.len() as u64 > MAX_RECEIPT {
        return Err(format!("the receipt is larger than {MAX_RECEIPT} bytes"));
    }
    Ok(bytes)
}

/// How many temporary names `write_receipt` tries before giving up.
pub const TEMP_ATTEMPTS: u32 = 8;

/// The `attempt`-th temporary name beside `p`: its extension replaced by
/// `tmp-<pid>-<attempt>` (so `blocks.txt` becomes `blocks.tmp-<pid>-<attempt>`).
pub fn temp_name(p: &Path, attempt: u32) -> PathBuf {
    p.with_extension(format!("tmp-{}-{attempt}", std::process::id()))
}

/// Write a receipt: into a fresh temporary beside it (`create_new`, so a planted link or a
/// stale file from a killed run is never written through or removed: the next name is tried),
/// then renamed over the target. A symlink at the target is replaced.
pub fn write_receipt(p: &Path, text: &str) -> Result<(), String> {
    validate_path(p)?;
    if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create the directory of {}: {}", show(p), e.kind()))?;
    }
    let mut staged = None;
    for attempt in 0..TEMP_ATTEMPTS {
        let tmp = temp_name(p, attempt);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => {
                staged = Some((tmp, file));
                break;
            }
            // Not ours to remove: try the next name.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(format!(
                    "cannot create the temporary file {}: {}",
                    show(&tmp),
                    e.kind()
                ))
            }
        }
    }
    let Some((tmp, mut file)) = staged else {
        return Err(format!(
            "cannot create a temporary file beside {}: {TEMP_ATTEMPTS} names are taken",
            show(p)
        ));
    };
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    written.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!(
            "cannot write the temporary file {}: {}",
            show(&tmp),
            e.kind()
        )
    })?;
    fs::rename(&tmp, p).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!(
            "cannot move {} into place as {}: {}",
            show(&tmp),
            show(p),
            e.kind()
        )
    })
}

/// The lines printed for a successful run: one per row, then the evidence that is gated and
/// printed but never committed (VER18 8.1).
pub fn report(g: &Generated) -> Vec<String> {
    let mut out = Vec::new();
    // The rung of a row that cites an invariant or a reset depends on the cited rows, which
    // may be in another report: resolve the citations over the whole receipt (VER18 8.8).
    let rungs = hw_proof::rungs(&g.rows);
    let mut next = 0;
    for r in &g.reports {
        let ev = &r.uncommitted.evidence;
        for row in &r.rows {
            let rung = format!("{:?}", rungs[next]).to_lowercase();
            next += 1;
            out.push(format!("{} rung {rung} domain {}", row.id, row.domain));
        }
        out.push(format!(
            "  conflicts {} check-work {} certificate {} control {}",
            ev.conflicts, ev.check_work, ev.certificate, r.uncommitted.control
        ));
    }
    out
}

/// A failure as the result of a command: exit 1, the finding on standard error.
fn finding_of(f: Failure) -> (u8, Vec<String>, Vec<String>) {
    (1u8, vec![], vec![f.to_string()])
}

/// A netlist the structural checks refuse (a cut that reaches a flop it should not, a glue whose
/// strobe is not the `D` pin it should be, a lane with the wrong flop count) is a finding about
/// the chip, `HW10`, exit 1: the same class as a failed claim, and not a usage or file error
/// (exit 2).
pub fn structural_refusal(why: &str) -> (u8, Vec<String>, Vec<String>) {
    finding_of(Failure::finding(
        hw_proof::Code::Hw10,
        format!("a structural check of the netlists refused them, so no claim was run: {why}"),
    ))
}

/// Run a command on the real netlists. Returns `(exit code, stdout lines, stderr lines)`.
pub fn run(cmd: &Cmd) -> (u8, Vec<String>, Vec<String>) {
    run_built(cmd, || {
        Blocks::build().and_then(|b| Specs::new(&b).map(|s| (b, s)))
    })
}

/// [`run`] with the build step injected, so a refused build can be tested end to end. Every
/// build error, a plain builder failure or a structural refusal alike, is reported as `HW10`
/// (exit 1): the builders return plain strings, so the two are not told apart, and the
/// conservative direction is a finding, not a usage error.
pub fn run_built(
    cmd: &Cmd,
    build: impl FnOnce() -> Result<(Blocks, Specs), String>,
) -> (u8, Vec<String>, Vec<String>) {
    if let Cmd::GenEvidence(_) | Cmd::CheckEvidence(_) = cmd {
        let receipts: Vec<PathBuf> = evidence::RECEIPTS.iter().map(PathBuf::from).collect();
        return run_evidence(cmd, &receipts);
    }
    match build() {
        Ok((blocks, specs)) => run_with(cmd, &blocks, &specs),
        Err(e) => structural_refusal(&e),
    }
}

/// Which receipt a proof command is about, and the path it names.
fn proof_target(cmd: &Cmd) -> Option<(Receipt, &Path, bool)> {
    match cmd {
        Cmd::Gen(p) => Some((Receipt::Blocks, p, true)),
        Cmd::Check(p) => Some((Receipt::Blocks, p, false)),
        Cmd::GenTop(p) => Some((Receipt::Top, p, true)),
        Cmd::CheckTop(p) => Some((Receipt::Top, p, false)),
        Cmd::GenEvidence(_)
        | Cmd::CheckEvidence(_)
        | Cmd::GenStructure(_)
        | Cmd::CheckStructure(_) => None,
    }
}

/// `gen-structure` and `check-structure`: the record of the claims that are not engine rows
/// (see [`crate::structure`]), on the real chip simulated as built by `build_top`.
pub fn run_structure(cmd: &Cmd, blocks: &Blocks) -> (u8, Vec<String>, Vec<String>) {
    let (Cmd::GenStructure(path) | Cmd::CheckStructure(path)) = cmd else {
        return (2, vec![], vec!["not a structure command".to_string()]);
    };
    if let Err(e) = validate_path(path) {
        return (2, vec![], vec![e]);
    }
    // A check reads the committed record first: a missing or unreadable file is a usage error
    // (exit 2) and must not cost a 840,000-clock simulation to find out.
    let committed = match cmd {
        Cmd::CheckStructure(_) => {
            match read_receipt(path).and_then(|b| {
                String::from_utf8(b).map_err(|_| "the structure record is not UTF-8".to_string())
            }) {
                Ok(t) => Some(t),
                Err(e) => return (2, vec![], vec![e]),
            }
        }
        _ => None,
    };
    let text = match ingotg1_netlist::build_top(crate::blocks::LANES, crate::blocks::WIDTH)
        .map_err(|e| format!("{e:?}"))
        .and_then(|nl| crate::structure::generate(blocks, &nl))
    {
        Ok(t) => t,
        Err(e) => {
            return finding_of(Failure::finding(
                hw_proof::Code::Hw10,
                format!("a structural or simulation check refused the chip: {e}"),
            ))
        }
    };
    let claims: Vec<String> = text
        .lines()
        .filter(|l| l.starts_with("claim "))
        .map(|l| l.split(" netlist ").next().unwrap_or(l).to_string())
        .collect();
    let Some(committed) = committed else {
        if let Err(e) = write_receipt(path, &text) {
            return (2, vec![], vec![e]);
        }
        let mut out = claims;
        out.push(format!("wrote {}", show(path)));
        return (0, out, vec![]);
    };
    match hw_proof::compare(&committed, &text) {
        Ok(()) => {
            let mut out = claims;
            out.push(format!("{} is current", show(path)));
            (0, out, vec![])
        }
        Err(f) => finding_of(f),
    }
}

/// [`run`] on given netlists and specifications (a test hands it a sabotaged netlist).
pub fn run_with(cmd: &Cmd, blocks: &Blocks, specs: &Specs) -> (u8, Vec<String>, Vec<String>) {
    let finding = finding_of;
    if let Cmd::GenStructure(_) | Cmd::CheckStructure(_) = cmd {
        return run_structure(cmd, blocks);
    }
    let Some((which, path, writing)) = proof_target(cmd) else {
        return (
            2,
            vec![],
            vec!["an evidence command needs run_evidence".to_string()],
        );
    };
    if writing {
        if let Err(e) = validate_path(path) {
            return (2, vec![], vec![e]);
        }
        let g = match generate(which, blocks, specs) {
            Ok(g) => g,
            Err(f) => return finding(f),
        };
        if let Err(e) = write_receipt(path, &g.text) {
            return (2, vec![], vec![e]);
        }
        let mut out = report(&g);
        out.push(format!("wrote {}", show(path)));
        (0, out, vec![])
    } else {
        let committed = match read_receipt(path) {
            Ok(b) => b,
            Err(e) => return (2, vec![], vec![e]),
        };
        match check_bytes(which, blocks, specs, &committed) {
            Ok(g) => {
                let mut out = report(&g);
                out.push(format!("{} is current", show(path)));
                (0, out, vec![])
            }
            Err(f) => finding(f),
        }
    }
}

/// Run an evidence command (`gen-evidence`, `check-evidence`) on the receipts at `receipts`
/// (the committed ones in [`evidence::RECEIPTS`] order). Same exit codes as [`run_with`]: 0 the
/// manifest was written or is current, 1 a finding (the receipts do not translate, or the
/// committed manifest is stale), 2 a bad path or an unreadable or unwritable file. It runs no
/// proof: a stale or tampered *receipt* is `check`'s finding, a stale *manifest* is this one's.
pub fn run_evidence(cmd: &Cmd, receipts: &[PathBuf]) -> (u8, Vec<String>, Vec<String>) {
    let (Cmd::GenEvidence(path) | Cmd::CheckEvidence(path)) = cmd else {
        return (
            2,
            vec![],
            vec!["a proof command needs run_with".to_string()],
        );
    };
    if let Err(e) = validate_path(path) {
        return (2, vec![], vec![e]);
    }
    let mut texts = Vec::new();
    for p in receipts {
        let bytes = match read_receipt(p) {
            Ok(b) => b,
            Err(e) => return (2, vec![], vec![e]),
        };
        match String::from_utf8(bytes) {
            Ok(t) => texts.push(t),
            Err(_) => {
                return (
                    2,
                    vec![],
                    vec![format!("the receipt {} is not UTF-8", show(p))],
                )
            }
        }
    }
    let names: Vec<String> = receipts
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let inputs: Vec<(&str, &str)> = names
        .iter()
        .map(String::as_str)
        .zip(texts.iter().map(String::as_str))
        .collect();
    let manifest = match evidence::manifest_text(&inputs) {
        Ok(m) => m,
        Err(e) => {
            return (
                1,
                vec![],
                vec![format!("cannot translate the receipts: {e}")],
            )
        }
    };
    let rows = manifest.matches("\"evidence\"").count();
    match cmd {
        Cmd::GenEvidence(_) => {
            if let Err(e) = write_receipt(path, &manifest) {
                return (2, vec![], vec![e]);
            }
            (
                0,
                vec![format!("wrote {} ({rows} claim rows)", show(path))],
                vec![],
            )
        }
        _ => {
            let committed = match read_receipt(path).and_then(|b| {
                String::from_utf8(b).map_err(|_| "the manifest is not UTF-8".to_string())
            }) {
                Ok(t) => t,
                Err(e) => return (2, vec![], vec![e]),
            };
            match evidence::compare(&committed, &manifest) {
                Ok(()) => (
                    0,
                    vec![format!("{} is current ({rows} claim rows)", show(path))],
                    vec![],
                ),
                Err(e) => (1, vec![], vec![e]),
            }
        }
    }
}

/// The whole program: arguments in, two writers out, exit code back. `main` only calls this,
/// so every path is testable. An argument that is not UTF-8 arrives as `None` and is a usage
/// error (exit 2), and a failed write to standard output is exit 2, never a panic.
pub fn main_with(args: &[Option<String>], out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let text: Option<Vec<String>> = args.iter().cloned().collect();
    let Some(cmd) = text.as_deref().and_then(parse) else {
        let _ = writeln!(
            err,
            "usage: ingotg1-proofs <gen|check|gen-top|check-top|gen-structure|check-structure> [--receipt <path>] | <gen-evidence|check-evidence> [--manifest <path>]"
        );
        return 2;
    };
    let (code, lines, errors) = run(&cmd);
    for l in errors {
        let _ = writeln!(err, "{l}");
    }
    let wrote = lines
        .iter()
        .try_for_each(|l| writeln!(out, "{l}"))
        .and_then(|()| out.flush());
    if wrote.is_err() {
        let _ = writeln!(err, "cannot write to standard output");
        return 2;
    }
    code
}
