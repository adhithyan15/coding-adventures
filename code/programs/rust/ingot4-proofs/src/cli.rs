//! # The command line: `gen` and `check`
//!
//! ```text
//! ingot4-proofs gen   [--receipt <path>]     run every claim, write the receipt
//! ingot4-proofs check [--receipt <path>]     run every claim again, compare byte for byte
//! ```
//!
//! The default receipt is `receipts/blocks.txt` (relative to the working directory, which is
//! the program directory in the BUILD). Exit 0: every gate passed (and, for `check`, the
//! committed receipt is current). Exit 1: a finding (`HW01` to `HW10`, or an internal error of
//! the engine). Exit 2: bad arguments or an unreadable, unwritable or oversized file.
//!
//! `check` never trusts the committed file: it regenerates the receipt in memory, which re-runs
//! the SAT miters, the DRAT checks, the enumerations and the controls, and then compares text.
//! The file is read as bytes (at most [`MAX_RECEIPT`], regular files only, never a symlink), so
//! a truncated, padded or non-UTF-8 receipt is a refusal, never a panic.

use crate::{check_bytes, generate, Blocks, Specs};
use hw_proof::{Failure, Generated};
use std::fs;
use std::io::Read;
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
}

/// Parse the arguments after the program name; `None` is a usage error.
pub fn parse(args: &[String]) -> Option<Cmd> {
    let (verb, rest) = args.split_first()?;
    let path = match rest {
        [] => PathBuf::from(DEFAULT_RECEIPT),
        [flag, p] if flag == "--receipt" => PathBuf::from(p),
        _ => return None,
    };
    match verb.as_str() {
        "gen" => Some(Cmd::Gen(path)),
        "check" => Some(Cmd::Check(path)),
        _ => None,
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

/// Read a receipt file: a regular file (not a symlink), at most [`MAX_RECEIPT`] bytes.
pub fn read_receipt(p: &Path) -> Result<Vec<u8>, String> {
    validate_path(p)?;
    let meta =
        fs::symlink_metadata(p).map_err(|e| format!("cannot stat the receipt: {}", e.kind()))?;
    if !meta.is_file() {
        return Err("the receipt must be a regular file, not a symlink or a directory".to_string());
    }
    let file = fs::File::open(p).map_err(|e| format!("cannot open the receipt: {}", e.kind()))?;
    // Read one byte more than the cap: a file over it is refused without reading the rest.
    let mut bytes = Vec::new();
    file.take(MAX_RECEIPT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read the receipt: {}", e.kind()))?;
    if bytes.len() as u64 > MAX_RECEIPT {
        return Err(format!("the receipt is larger than {MAX_RECEIPT} bytes"));
    }
    Ok(bytes)
}

/// Write a receipt: into a fresh temporary beside it (`create_new`, so a planted link is never
/// written through), then renamed over the target. A symlink at the target is replaced.
pub fn write_receipt(p: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    validate_path(p)?;
    if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create the directory: {}", e.kind()))?;
    }
    let tmp = p.with_extension(format!("tmp-{}", std::process::id()));
    // `create_new` fails if the name exists, and then it is not ours to remove.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("cannot write the receipt: {}", e.kind()))?;
    if let Err(e) = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot write the receipt: {}", e.kind()));
    }
    drop(file);
    fs::rename(&tmp, p).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("cannot move the receipt into place: {}", e.kind())
    })
}

/// The lines printed for a successful run: one per row, then the evidence that is gated and
/// printed but never committed (VER18 8.1).
pub fn report(g: &Generated) -> Vec<String> {
    let mut out = Vec::new();
    for r in &g.reports {
        let ev = &r.uncommitted.evidence;
        for row in &r.rows {
            let rung = format!("{:?}", hw_proof::rung_of(row)).to_lowercase();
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
