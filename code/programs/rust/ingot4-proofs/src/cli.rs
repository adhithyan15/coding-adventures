//! # The command line: `gen` and `check`
//!
//! ```text
//! ingot4-proofs gen   [--receipt <path>]     run every claim, write the receipt
//! ingot4-proofs check [--receipt <path>]     run every claim again, compare byte for byte
//! ingot4-proofs gen-cpu   [--receipt <path>] the same for the whole-CPU claims (`cpu.rs`)
//! ingot4-proofs check-cpu [--receipt <path>]
//! ingot4-proofs gen-evidence   [--manifest <path>]  receipts -> evidence/hw-claims.json (evidence.rs)
//! ingot4-proofs check-evidence [--manifest <path>]  regenerate from the receipts, compare byte for byte
//! ingot4-proofs check-flatten                       every cited flat netlist is the flattening of its source (flatcheck.rs)
//! ingot4-proofs gen-boundary   [--receipt <path>]   clock/reset structural checks (boundary.rs)
//! ingot4-proofs check-boundary [--receipt <path>]   run them again, compare byte for byte
//! ingot4-proofs gen-cpu-frame / check-cpu-frame [--receipt <path>]   the first-byte frame claims (`cpu_frame.rs`)
//! ingot4-proofs gen-mutation / check-mutation [--sample] [--receipt <path>]   the mutation audit (`mutation.rs`)
//! ingot4-proofs gen-step-mutation / check-step-mutation [--receipt <path>]   the sweep of the Warrant `step` (`step_sweep.rs`)
//! ingot4-proofs gen-adequacy-evidence / check-adequacy-evidence [--manifest <path>]   receipts/mutation.txt -> evidence/hw-adequacy.json
//! ```
//!
//! The two boundary verbs run `hw_proof::boundary` on every netlist the proof receipts cite,
//! and `check-boundary` also requires the cited set (read from `receipts/blocks.txt` and
//! `receipts/cpu.txt`) to equal the checked set. Run them after `check` and `check-cpu`.
//!
//! The two evidence verbs read `receipts/blocks.txt` and `receipts/cpu.txt` and prove nothing
//! themselves: they translate what `check` and `check-cpu` establish into the claim rows the
//! release gate reads, and `check-evidence` fails when the committed manifest is not exactly
//! that translation of the committed receipts.
//!
//! The default receipt is `receipts/blocks.txt` for the block claims and `receipts/cpu.txt`
//! for the whole-CPU refinement (relative to the working directory, which is the program
//! directory in the BUILD). Exit 0: every gate passed (and, for `check`, the
//! committed receipt is current). Exit 1: a finding (`HW01` to `HW10`, or an internal error of
//! the engine). Exit 2: bad arguments or an unreadable, unwritable or oversized file.
//!
//! `check` never trusts the committed file: it regenerates the receipt in memory, which re-runs
//! the SAT miters, the DRAT checks, the enumerations and the controls, and then compares text.
//! The file is read as bytes (at most [`MAX_RECEIPT`]), so a truncated, padded or non-UTF-8
//! receipt is a refusal, never a panic. A path that is a symlink or not a regular file is
//! refused before it is opened, and the opened handle is checked to be a regular file again.
//! What this does not guarantee: a link swapped in between the check and the open by another
//! process is followed (without `libc`, and no `unsafe`, there is no `O_NOFOLLOW`); the handle
//! check and the size cap bound what such a swap can do, they do not prevent it.

use crate::boundary;
use crate::cpu::{self, CpuSpecs, Cpus};
use crate::cpu_frame::{self, FrameSpecs};
use crate::mutation::{self, Mode};
use crate::step_sweep;
use crate::{check_bytes, evidence, flatcheck, generate, Blocks, Specs};
use hw_proof::{Failure, Generated};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// The receipt, relative to the program directory.
pub const DEFAULT_RECEIPT: &str = "receipts/blocks.txt";
/// The largest receipt `check` will read: the real one is about 4 KiB.
pub const MAX_RECEIPT: u64 = 1 << 20;

/// What the command line asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// Run the claims and write the receipt.
    Gen(PathBuf),
    /// Run the claims and compare with the committed receipt.
    Check(PathBuf),
    /// Run the whole-CPU claims and write their receipt.
    GenCpu(PathBuf),
    /// Run the whole-CPU claims and compare with the committed receipt.
    CheckCpu(PathBuf),
    /// Translate the committed receipts into the claim manifest and write it.
    GenEvidence(PathBuf),
    /// Translate the committed receipts and compare with the committed manifest.
    CheckEvidence(PathBuf),
    /// Hold every cited flat netlist against its hierarchical source, and bind the committed
    /// receipts to them (`flatcheck.rs`).
    CheckFlatten,
    /// Check the clock and reset structure of every cited netlist and write the receipt.
    GenBoundary(PathBuf),
    /// The same, compared with the committed receipt.
    CheckBoundary(PathBuf),
    /// Run the first-byte frame claims of the CPU and write their receipt (`cpu_frame.rs`).
    GenCpuFrame(PathBuf),
    /// Run the first-byte frame claims and compare with the committed receipt.
    CheckCpuFrame(PathBuf),
    /// Run the mutation audit and write its receipt (VER18 7.6).
    GenMutation(Mode, PathBuf),
    /// Run the mutation audit and compare with the committed receipt, byte for byte.
    CheckMutation(Mode, PathBuf),
    /// Run the mutation sweep of the Warrant `step` model and write its receipt.
    GenStepMutation(PathBuf),
    /// Run the sweep and compare with the committed receipt, byte for byte.
    CheckStepMutation(PathBuf),
    /// Translate the committed mutation receipt into the adequacy manifest and write it.
    GenAdequacyEvidence(PathBuf),
    /// Translate the committed mutation receipt and compare with the committed manifest.
    CheckAdequacyEvidence(PathBuf),
}

/// Parse the arguments after the program name; `None` is a usage error.
pub fn parse(args: &[String]) -> Option<Cmd> {
    let (verb, rest) = args.split_first()?;
    if verb == "check-flatten" {
        return rest.is_empty().then_some(Cmd::CheckFlatten);
    }
    if let "gen-mutation" | "check-mutation" = verb.as_str() {
        let (mode, rest) = match rest.split_first() {
            Some((f, r)) if f == "--sample" => (Mode::SAMPLE, r),
            _ => (Mode::FULL, rest),
        };
        let path = match rest {
            [] => PathBuf::from(mode.default_receipt()),
            [f, p] if f == "--receipt" => PathBuf::from(p),
            _ => return None,
        };
        return Some(if verb == "gen-mutation" {
            Cmd::GenMutation(mode, path)
        } else {
            Cmd::CheckMutation(mode, path)
        });
    }
    if let "gen-adequacy-evidence" | "check-adequacy-evidence" = verb.as_str() {
        let path = match rest {
            [] => PathBuf::from(mutation::DEFAULT_MANIFEST),
            [f, p] if f == "--manifest" => PathBuf::from(p),
            _ => return None,
        };
        return Some(if verb == "gen-adequacy-evidence" {
            Cmd::GenAdequacyEvidence(path)
        } else {
            Cmd::CheckAdequacyEvidence(path)
        });
    }
    let (default, flag) = match verb.as_str() {
        "gen" | "check" => (DEFAULT_RECEIPT, "--receipt"),
        "gen-cpu" | "check-cpu" => (cpu::DEFAULT_RECEIPT, "--receipt"),
        "gen-cpu-frame" | "check-cpu-frame" => (cpu_frame::DEFAULT_RECEIPT, "--receipt"),
        "gen-evidence" | "check-evidence" => (evidence::DEFAULT_MANIFEST, "--manifest"),
        "gen-boundary" | "check-boundary" => (boundary::DEFAULT_RECEIPT, "--receipt"),
        "gen-step-mutation" | "check-step-mutation" => (step_sweep::DEFAULT_RECEIPT, "--receipt"),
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
        "gen-cpu" => Some(Cmd::GenCpu(path)),
        "check-cpu" => Some(Cmd::CheckCpu(path)),
        "gen-cpu-frame" => Some(Cmd::GenCpuFrame(path)),
        "check-cpu-frame" => Some(Cmd::CheckCpuFrame(path)),
        "gen-evidence" => Some(Cmd::GenEvidence(path)),
        "gen-boundary" => Some(Cmd::GenBoundary(path)),
        "check-boundary" => Some(Cmd::CheckBoundary(path)),
        "gen-step-mutation" => Some(Cmd::GenStepMutation(path)),
        "check-step-mutation" => Some(Cmd::CheckStepMutation(path)),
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

/// Run a command on the real blocks. Returns `(exit code, stdout lines, stderr lines)`.
pub fn run(cmd: &Cmd) -> (u8, Vec<String>, Vec<String>) {
    if let Cmd::CheckFlatten = cmd {
        let receipts: Vec<(PathBuf, flatcheck::ReceiptKind)> = flatcheck::RECEIPTS
            .iter()
            .map(|&(p, kind)| (PathBuf::from(p), kind))
            .collect();
        return run_flatten(flatcheck::items(), &receipts);
    }
    if let Cmd::GenMutation(..) | Cmd::CheckMutation(..) = cmd {
        return run_mutation(cmd);
    }
    if let Cmd::GenAdequacyEvidence(_) | Cmd::CheckAdequacyEvidence(_) = cmd {
        return run_adequacy_evidence(cmd);
    }
    if let Cmd::GenStepMutation(path) = cmd {
        return run_step_mutation(path, false, step_sweep::run);
    }
    if let Cmd::CheckStepMutation(path) = cmd {
        return run_step_mutation(path, true, step_sweep::run);
    }
    if let Cmd::GenEvidence(_) | Cmd::CheckEvidence(_) = cmd {
        let receipts: Vec<PathBuf> = evidence::RECEIPTS.iter().map(PathBuf::from).collect();
        return run_evidence(cmd, &receipts);
    }
    if let Cmd::GenBoundary(_) | Cmd::CheckBoundary(_) = cmd {
        let proofs: Vec<PathBuf> = evidence::RECEIPTS.iter().map(PathBuf::from).collect();
        return match (Blocks::build(), Cpus::build()) {
            (Ok(b), Ok(c)) => run_boundary(cmd, &boundary::netlists(&b, &c), &proofs),
            (Err(e), _) | (_, Err(e)) => {
                (2, vec![], vec![format!("cannot build the netlists: {e}")])
            }
        };
    }
    if let Cmd::GenCpuFrame(_) | Cmd::CheckCpuFrame(_) = cmd {
        return match Cpus::build().and_then(|c| CpuSpecs::new(&c).map(|s| (c, s))) {
            Ok((cpus, specs)) => match FrameSpecs::new([&specs.w8, &specs.w12]) {
                Ok(f) => run_frame_with(cmd, &cpus, &specs, &f),
                Err(e) => (
                    2,
                    vec![],
                    vec![format!("cannot build the frame claims: {e}")],
                ),
            },
            Err(e) => (
                2,
                vec![],
                vec![format!("cannot build the CPU netlists: {e}")],
            ),
        };
    }
    if let Cmd::GenCpu(_) | Cmd::CheckCpu(_) = cmd {
        return run_cpu_built(
            cmd,
            Cpus::build().and_then(|c| CpuSpecs::new(&c).map(|s| (c, s))),
        );
    }
    let blocks = match Blocks::build() {
        Ok(b) => b,
        Err(e) => return (2, vec![], vec![format!("cannot build the netlists: {e}")]),
    };
    run_with(cmd, &blocks, &Specs::default())
}

/// [`run`] on given blocks and specifications (a test hands it a sabotaged netlist).
pub fn run_with(cmd: &Cmd, blocks: &Blocks, specs: &Specs) -> (u8, Vec<String>, Vec<String>) {
    let finding = |f: Failure| (1u8, vec![], vec![f.to_string()]);
    match cmd {
        // The whole-CPU commands have their own runner; handing one to this one is a usage error.
        Cmd::GenCpu(_) | Cmd::CheckCpu(_) | Cmd::GenCpuFrame(_) | Cmd::CheckCpuFrame(_) => (
            2,
            vec![],
            vec!["a whole-CPU command needs run_cpu_with".to_string()],
        ),
        Cmd::GenEvidence(_) | Cmd::CheckEvidence(_) => (
            2,
            vec![],
            vec!["an evidence command needs run_evidence".to_string()],
        ),
        Cmd::CheckFlatten => (
            2,
            vec![],
            vec!["check-flatten needs run_flatten".to_string()],
        ),
        Cmd::GenBoundary(_) | Cmd::CheckBoundary(_) => (
            2,
            vec![],
            vec!["a boundary command needs run_boundary".to_string()],
        ),
        Cmd::GenMutation(..)
        | Cmd::CheckMutation(..)
        | Cmd::GenAdequacyEvidence(_)
        | Cmd::CheckAdequacyEvidence(_) => (
            2,
            vec![],
            vec!["a mutation command needs run_mutation".to_string()],
        ),
        Cmd::GenStepMutation(_) | Cmd::CheckStepMutation(_) => (
            2,
            vec![],
            vec!["a step sweep command needs run_step_mutation".to_string()],
        ),
        Cmd::Gen(path) => {
            if let Err(e) = validate_path(path) {
                return (2, vec![], vec![e]);
            }
            let g = match generate(blocks, specs) {
                Ok(g) => g,
                Err(f) => return finding(f),
            };
            if let Err(e) = write_receipt(path, &g.text) {
                return (2, vec![], vec![e]);
            }
            let mut out = report(&g);
            out.push(format!("wrote {}", show(path)));
            (0, out, vec![])
        }
        Cmd::Check(path) => {
            let committed = match read_receipt(path) {
                Ok(b) => b,
                Err(e) => return (2, vec![], vec![e]),
            };
            match check_bytes(blocks, specs, &committed) {
                Ok(g) => {
                    let mut out = report(&g);
                    out.push(format!("{} is current", show(path)));
                    (0, out, vec![])
                }
                Err(f) => finding(f),
            }
        }
    }
}

/// [`run_cpu_with`] on netlists that may have failed to build (exit 2, with the reason).
pub fn run_cpu_built(
    cmd: &Cmd,
    built: Result<(Cpus, CpuSpecs), String>,
) -> (u8, Vec<String>, Vec<String>) {
    match built {
        Ok((cpus, specs)) => run_cpu_with(cmd, &cpus, &specs),
        Err(e) => (
            2,
            vec![],
            vec![format!("cannot build the CPU netlists: {e}")],
        ),
    }
}

/// Run a whole-CPU command on given netlists and specifications (`gen-cpu`, `check-cpu`).
/// Same exit codes as [`run_with`]; a block command is a usage error here.
pub fn run_cpu_with(cmd: &Cmd, cpus: &Cpus, specs: &CpuSpecs) -> (u8, Vec<String>, Vec<String>) {
    let finding = |f: Failure| (1u8, vec![], vec![f.to_string()]);
    match cmd {
        Cmd::GenCpu(path) => {
            if let Err(e) = validate_path(path) {
                return (2, vec![], vec![e]);
            }
            let g = match cpu::generate(cpus, specs) {
                Ok(g) => g,
                Err(f) => return finding(f),
            };
            if let Err(e) = write_receipt(path, &g.text) {
                return (2, vec![], vec![e]);
            }
            let mut out = report(&g);
            out.push(format!("wrote {}", show(path)));
            (0, out, vec![])
        }
        Cmd::CheckCpu(path) => {
            let committed = match read_receipt(path) {
                Ok(b) => b,
                Err(e) => return (2, vec![], vec![e]),
            };
            match cpu::check_bytes(cpus, specs, &committed) {
                Ok(g) => {
                    let mut out = report(&g);
                    out.push(format!("{} is current", show(path)));
                    (0, out, vec![])
                }
                Err(f) => finding(f),
            }
        }
        _ => (
            2,
            vec![],
            vec!["a block command needs run_with".to_string()],
        ),
    }
}

/// Run a first-byte frame command (`gen-cpu-frame`, `check-cpu-frame`): the same exit codes as
/// [`run_cpu_with`].
pub fn run_frame_with(
    cmd: &Cmd,
    cpus: &Cpus,
    specs: &CpuSpecs,
    frame: &FrameSpecs,
) -> (u8, Vec<String>, Vec<String>) {
    let finding = |f: Failure| (1u8, vec![], vec![f.to_string()]);
    let parts = [&specs.w8, &specs.w12];
    match cmd {
        Cmd::GenCpuFrame(path) => {
            if let Err(e) = validate_path(path) {
                return (2, vec![], vec![e]);
            }
            let g = match cpu_frame::generate(cpus, parts, frame) {
                Ok(g) => g,
                Err(f) => return finding(f),
            };
            if let Err(e) = write_receipt(path, &g.text) {
                return (2, vec![], vec![e]);
            }
            let mut out = report(&g);
            out.push(format!("wrote {}", show(path)));
            (0, out, vec![])
        }
        Cmd::CheckCpuFrame(path) => {
            let committed = match read_receipt(path) {
                Ok(b) => b,
                Err(e) => return (2, vec![], vec![e]),
            };
            match cpu_frame::check_bytes(cpus, parts, frame, &committed) {
                Ok(g) => {
                    let mut out = report(&g);
                    out.push(format!("{} is current", show(path)));
                    (0, out, vec![])
                }
                Err(f) => finding(f),
            }
        }
        _ => (2, vec![], vec!["not a frame command".to_string()]),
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
            vec!["a proof command needs run_with or run_cpu_with".to_string()],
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

/// `check-flatten` on given items and receipt files: every item must be the flattening of its
/// source, and every identity the receipts cite must be one of them.  Each receipt comes with
/// the kind the caller expects it to be, which decides the parser's rules (#22657).  Exit 0: both hold. Exit 1:
/// a refusal (the reason names the netlist and the part that differs). Exit 2: the items did
/// not build, or a receipt is unreadable or not UTF-8.
pub fn run_flatten(
    built: Result<Vec<flatcheck::Item>, String>,
    receipts: &[(PathBuf, flatcheck::ReceiptKind)],
) -> (u8, Vec<String>, Vec<String>) {
    let items = match built {
        Ok(i) => i,
        Err(e) => return (2, vec![], vec![format!("cannot build the netlists: {e}")]),
    };
    let mut cited = Vec::new();
    for (p, kind) in receipts {
        let text = match read_receipt(p).and_then(|b| {
            String::from_utf8(b).map_err(|_| format!("the receipt {} is not UTF-8", show(p)))
        }) {
            Ok(t) => t,
            Err(e) => return (2, vec![], vec![e]),
        };
        match flatcheck::citations(&text, *kind) {
            Ok(mut c) => cited.append(&mut c),
            Err(e) => return (1, vec![], vec![format!("{}: {e}", show(p))]),
        }
    }
    let rows = match flatcheck::check_items(&items) {
        Ok(r) => r,
        Err(e) => return (1, vec![], vec![e]),
    };
    match flatcheck::bind(&rows, &cited) {
        Ok(b) => (0, flatcheck::report(&rows, &b), vec![]),
        Err(e) => (1, vec![], vec![e]),
    }
}

/// Run a boundary command (`gen-boundary`, `check-boundary`) on given netlists, against the proof
/// receipts at `proofs` (the committed ones in [`evidence::RECEIPTS`] order). Exit 0: the receipt
/// was written or is current; 1: a finding (a netlist is refused, the cited and checked sets
/// differ, or the committed receipt is stale); 2: a bad path or an unreadable or unwritable file.
/// The structural check is deterministic and cheap, so `check` simply regenerates and compares.
pub fn run_boundary(
    cmd: &Cmd,
    nets: &[boundary::Labelled<'_>],
    proofs: &[PathBuf],
) -> (u8, Vec<String>, Vec<String>) {
    let (Cmd::GenBoundary(path) | Cmd::CheckBoundary(path)) = cmd else {
        return (
            2,
            vec![],
            vec!["a proof command needs run_with or run_cpu_with".to_string()],
        );
    };
    if let Err(e) = validate_path(path) {
        return (2, vec![], vec![e]);
    }
    let mut texts = Vec::new();
    for p in proofs {
        match read_receipt(p).map(String::from_utf8) {
            Ok(Ok(t)) => texts.push(t),
            Ok(Err(_)) => {
                return (
                    2,
                    vec![],
                    vec![format!("the receipt {} is not UTF-8", show(p))],
                )
            }
            Err(e) => return (2, vec![], vec![e]),
        }
    }
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let text = match boundary::generate_covering(nets, &refs) {
        Ok(t) => t,
        Err(e) => return (1, vec![], vec![e]),
    };
    let rows = text.matches("\nclaim ").count();
    if let Cmd::GenBoundary(_) = cmd {
        return match write_receipt(path, &text) {
            Ok(()) => (
                0,
                vec![format!("wrote {} ({rows} claim rows)", show(path))],
                vec![],
            ),
            Err(e) => (2, vec![], vec![e]),
        };
    }
    let committed = match read_receipt(path).and_then(|b| {
        String::from_utf8(b).map_err(|_| "the boundary receipt is not UTF-8".to_string())
    }) {
        Ok(t) => t,
        Err(e) => return (2, vec![], vec![e]),
    };
    match evidence::compare_named("boundary receipt", "gen-boundary", &committed, &text) {
        Ok(()) => (
            0,
            vec![format!("{} is current ({rows} claim rows)", show(path))],
            vec![],
        ),
        Err(e) => (1, vec![], vec![e]),
    }
}

/// The summary lines of an audit: one per netlist, then the verdict.
fn mutation_summary(a: &mutation::Audit) -> Vec<String> {
    let mut out = Vec::new();
    for r in &a.reports {
        let c = r.counts();
        out.push(format!(
            "{} mutants {} killed {} equivalent {} unknown {} gaps {}",
            r.target, c.mutants, c.killed, c.equivalent, c.unknown, c.gaps
        ));
    }
    out
}

/// `gen-mutation` and `check-mutation`: run the audit. Exit 0: the audit
/// has no gap and no unknown mutant and every vacuity row passes (and, for `check`, the
/// committed receipt is byte for byte what the run wrote). Exit 1: a gap, an unknown mutant, a
/// failed vacuity row or a stale receipt. Exit 2: a bad path or a file problem.
pub fn run_mutation(cmd: &Cmd) -> (u8, Vec<String>, Vec<String>) {
    let (mode, path, check) = match cmd {
        Cmd::GenMutation(m, p) => (*m, p, false),
        Cmd::CheckMutation(m, p) => (*m, p, true),
        _ => return (2, vec![], vec!["not a mutation command".to_string()]),
    };
    if let Err(e) = validate_path(path) {
        return (2, vec![], vec![e]);
    }
    // A missing or unreadable committed receipt is found before the minutes of work.
    let committed = if check {
        match read_receipt(path)
            .and_then(|b| String::from_utf8(b).map_err(|_| "the receipt is not UTF-8".to_string()))
        {
            Ok(t) => Some(t),
            Err(e) => return (2, vec![], vec![e]),
        }
    } else {
        None
    };
    let a = match mutation::audit(mode) {
        Ok(a) => a,
        Err(e) => return (2, vec![], vec![format!("cannot run the audit: {e}")]),
    };
    let mut out = mutation_summary(&a);
    if !a.ok {
        let mut err = vec![
            "the audit found a gap, an unknown mutant or a failed vacuity row (see the lines `gap`, `unknown` and `FAIL` of the receipt text)".to_string(),
        ];
        for l in a.text.lines().filter(|l| {
            l.starts_with("gap ") || l.starts_with("unknown ") || l.contains(" verdict FAIL")
        }) {
            err.push(l.chars().take(240).collect());
        }
        return (1, out, err);
    }
    if let Some(committed) = committed {
        if let Err(f) = hw_proof::compare(&committed, &a.text) {
            return (1, out, vec![f.to_string()]);
        }
        out.push(format!("{} is current", show(path)));
        // A sample run is only evidence about the full receipt if the two agree: the full
        // receipt's identity, claim sets, mutant counts, equivalents and vacuity section are
        // re-derived against it (the full table itself is `check-mutation` without `--sample`).
        if mode.stride > 1 {
            let full = match read_receipt(Path::new(mutation::RECEIPT_FULL)).and_then(|b| {
                String::from_utf8(b).map_err(|_| "the full receipt is not UTF-8".to_string())
            }) {
                Ok(t) => t,
                Err(e) => return (2, out, vec![e]),
            };
            if let Err(e) = mutation::cross_check(&a.text, &full, &a.totals) {
                return (
                    1,
                    out,
                    vec![format!("the sample disagrees with the full receipt: {e}")],
                );
            }
            out.push(format!(
                "{} agrees with {} (identity, claims, mutant counts, equivalents, vacuity)",
                show(path),
                mutation::RECEIPT_FULL
            ));
        }
        return (0, out, vec![]);
    }
    if let Err(e) = write_receipt(path, &a.text) {
        return (2, out, vec![e]);
    }
    out.push(format!("wrote {}", show(path)));
    (0, out, vec![])
}

/// `gen-adequacy-evidence` and `check-adequacy-evidence`: the adequacy manifest is a pure
/// function of the committed full receipt, so this runs no audit.
pub fn run_adequacy_evidence(cmd: &Cmd) -> (u8, Vec<String>, Vec<String>) {
    let (Cmd::GenAdequacyEvidence(path) | Cmd::CheckAdequacyEvidence(path)) = cmd else {
        return (
            2,
            vec![],
            vec!["not an adequacy evidence command".to_string()],
        );
    };
    if let Err(e) = validate_path(path) {
        return (2, vec![], vec![e]);
    }
    let receipt = match read_receipt(Path::new(mutation::RECEIPT_FULL))
        .and_then(|b| String::from_utf8(b).map_err(|_| "the receipt is not UTF-8".to_string()))
    {
        Ok(t) => t,
        Err(e) => return (2, vec![], vec![e]),
    };
    let manifest = match mutation::evidence_text(mutation::RECEIPT_FULL, &receipt) {
        Ok(m) => m,
        Err(e) => {
            return (
                1,
                vec![],
                vec![format!("cannot translate the receipt: {e}")],
            )
        }
    };
    let rows = manifest.matches("\"kind\"").count();
    if let Cmd::GenAdequacyEvidence(_) = cmd {
        if let Err(e) = write_receipt(path, &manifest) {
            return (2, vec![], vec![e]);
        }
        return (
            0,
            vec![format!("wrote {} ({rows} rows)", show(path))],
            vec![],
        );
    }
    let committed = match read_receipt(path)
        .and_then(|b| String::from_utf8(b).map_err(|_| "the manifest is not UTF-8".to_string()))
    {
        Ok(t) => t,
        Err(e) => return (2, vec![], vec![e]),
    };
    match evidence::compare(&committed, &manifest) {
        Ok(()) => (
            0,
            vec![format!("{} is current ({rows} rows)", show(path))],
            vec![],
        ),
        Err(e) => (1, vec![], vec![e]),
    }
}

/// Run a sweep command. The sweep is passed in, so a test can hand in a failing report. A
/// survivor is a finding (exit 1) and nothing is written.
pub fn run_step_mutation(
    path: &Path,
    check: bool,
    sweep: impl FnOnce() -> Result<step_sweep::Report, String>,
) -> (u8, Vec<String>, Vec<String>) {
    if let Err(e) = validate_path(path) {
        return (2, vec![], vec![e]);
    }
    // A missing committed receipt is found before the work.
    let committed = match check.then(|| read_receipt(path)).transpose() {
        Ok(c) => c,
        Err(e) => return (2, vec![], vec![e]),
    };
    let report = match sweep() {
        Ok(r) => r,
        Err(e) => return (1, vec![], vec![format!("cannot run the sweep: {e}")]),
    };
    let text = report.render();
    let totals: Vec<String> = text.lines().take(6).map(str::to_string).collect();
    let failures = report.failures();
    if !failures.is_empty() {
        let shown = failures.iter().take(20);
        let mut err = vec![format!("{} edit(s) fail the sweep", failures.len())];
        err.extend(shown.map(|f| f.chars().take(240).collect()));
        return (1, totals, err);
    }
    let mut out = totals;
    match committed {
        Some(c) if c == text.as_bytes() => out.push(format!("{} is current", show(path))),
        Some(_) => {
            let msg = format!("{} is stale: run gen-step-mutation", show(path));
            return (1, out, vec![msg]);
        }
        None => match write_receipt(path, &text) {
            Ok(()) => out.push(format!("wrote {}", show(path))),
            Err(e) => return (2, out, vec![e]),
        },
    }
    (0, out, vec![])
}

/// The whole program: arguments in, two writers out, exit code back. `main` only calls this,
/// so every path is testable. An argument that is not UTF-8 arrives as `None` and is a usage
/// error (exit 2), and a failed write to standard output is exit 2, never a panic.
pub fn main_with(args: &[Option<String>], out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let text: Option<Vec<String>> = args.iter().cloned().collect();
    let Some(cmd) = text.as_deref().and_then(parse) else {
        let _ = writeln!(
            err,
            "usage: ingot4-proofs <gen|check|gen-cpu|check-cpu|gen-cpu-frame|check-cpu-frame> [--receipt <path>] | <gen-evidence|check-evidence|gen-adequacy-evidence|check-adequacy-evidence> [--manifest <path>] | <gen-mutation|check-mutation> [--sample] [--receipt <path>] | <gen-step-mutation|check-step-mutation> [--receipt <path>] | check-flatten | <gen-boundary|check-boundary> [--receipt <path>]"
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
