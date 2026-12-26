//! Where the repository's Warrant documents live, for the tests that check all of them.
//!
//! ```text
//! code/specs/
//!   gf256.warrant               a document directly in code/specs
//!   contracts/
//!     lz77/
//!       lz77.warrant            a contract: the file is named after its directory
//!       README.md
//! ```
//!
//! Under `contracts/` there is exactly one legal place for a `.warrant` file.
//! Anything else is an ERROR, not something to skip: a skipped document is one
//! that is never parsed, so a misplaced file or a link would look checked when
//! it was not.

use std::fs;
use std::path::{Path, PathBuf};

fn is_warrant(path: &Path) -> bool {
    path.extension().is_some_and(|x| x == "warrant")
}

/// The entries of `dir`, each with its own (not followed) file type.
fn entries(dir: &Path) -> Result<Vec<(PathBuf, fs::FileType)>, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(fail)? {
        let entry = entry.map_err(fail)?;
        out.push((entry.path(), entry.file_type().map_err(fail)?));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// A directory below `contracts/<c>/` may hold other files, but no document and no link.
fn refuse_documents_below(dir: &Path) -> Result<(), String> {
    for (path, kind) in entries(dir)? {
        if kind.is_symlink() {
            return Err(format!("{}: symlinks are refused", path.display()));
        } else if kind.is_dir() {
            refuse_documents_below(&path)?;
        } else if is_warrant(&path) {
            return Err(format!("{}: nested too deeply", path.display()));
        }
    }
    Ok(())
}

/// Add `contracts/<c>/<c>.warrant` for every contract directory to `out`.
fn contract_documents(contracts: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    match fs::symlink_metadata(contracts) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", contracts.display())),
        Ok(m) if !m.is_dir() => {
            return Err(format!("{}: must be a real directory", contracts.display()))
        }
        Ok(_) => {}
    }
    for (path, kind) in entries(contracts)? {
        if kind.is_symlink() {
            return Err(format!("{}: symlinks are refused", path.display()));
        }
        if !kind.is_dir() {
            if is_warrant(&path) {
                return Err(format!(
                    "{}: must be contracts/<c>/<c>.warrant",
                    path.display()
                ));
            }
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let legal_name = name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        let wanted = format!("{name}.warrant");
        for (child, kind) in entries(&path)? {
            if kind.is_symlink() {
                return Err(format!("{}: symlinks are refused", child.display()));
            }
            if kind.is_dir() {
                refuse_documents_below(&child)?;
            } else if is_warrant(&child) {
                if !legal_name || child.file_name().and_then(|n| n.to_str()) != Some(&wanted) {
                    return Err(format!(
                        "{}: must be contracts/<c>/<c>.warrant",
                        child.display()
                    ));
                }
                out.push(child);
            }
        }
    }
    Ok(())
}

/// Every Warrant document under the specs directory `specs`, sorted: the ones
/// directly in it, then the contracts.
pub fn warrant_documents(specs: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out: Vec<PathBuf> = entries(specs)?
        .into_iter()
        .map(|(path, _)| path)
        .filter(|p| is_warrant(p))
        .collect();
    contract_documents(&specs.join("contracts"), &mut out)?;
    Ok(out)
}
