//! # The command line: `gen` and `check`
//!
//! ```text
//! ingot4-proofs gen   [--receipt <path>]     run every claim, write the receipt
//! ingot4-proofs check [--receipt <path>]     run every claim again, compare byte for byte
//! ingot4-proofs gen-cpu   [--receipt <path>] the same for the whole-CPU claims (`cpu.rs`)
//! ingot4-proofs check-cpu [--receipt <path>]
//! ```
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

use crate::cpu::{self, CpuSpecs, Cpus};
use crate::{check_bytes, generate, Blocks, Specs};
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
}

/// Parse the arguments after the program name; `None` is a usage error.
pub fn parse(args: &[String]) -> Option<Cmd> {
    let (verb, rest) = args.split_first()?;
    let default = match verb.as_str() {
        "gen" | "check" => DEFAULT_RECEIPT,
        "gen-cpu" | "check-cpu" => cpu::DEFAULT_RECEIPT,
        _ => return None,
    };
    let path = match rest {
        [] => PathBuf::from(default),
        [flag, p] if flag == "--receipt" => PathBuf::from(p),
        _ => return None,
    };
    match verb.as_str() {
        "gen" => Some(Cmd::Gen(path)),
        "check" => Some(Cmd::Check(path)),
        "gen-cpu" => Some(Cmd::GenCpu(path)),
        _ => Some(Cmd::CheckCpu(path)),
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
        Cmd::GenCpu(_) | Cmd::CheckCpu(_) => (
            2,
            vec![],
            vec!["a whole-CPU command needs run_cpu_with".to_string()],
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
            out.push(format!("wrote {}", path.display()));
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
                    out.push(format!("{} is current", path.display()));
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
            out.push(format!("wrote {}", path.display()));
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
                    out.push(format!("{} is current", path.display()));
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

/// The whole program: arguments in, two writers out, exit code back. `main` only calls this,
/// so every path is testable. An argument that is not UTF-8 arrives as `None` and is a usage
/// error (exit 2), and a failed write to standard output is exit 2, never a panic.
pub fn main_with(args: &[Option<String>], out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let text: Option<Vec<String>> = args.iter().cloned().collect();
    let Some(cmd) = text.as_deref().and_then(parse) else {
        let _ = writeln!(
            err,
            "usage: ingot4-proofs <gen|check|gen-cpu|check-cpu> [--receipt <path>]"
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
