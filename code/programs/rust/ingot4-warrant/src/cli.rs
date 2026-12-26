//! # `cli`: `gen` and `check`
//!
//! ```text
//!   ingot4-warrant gen   [--receipt PATH]    solve, check the certificates, write the receipt
//!   ingot4-warrant check [--receipt PATH]    the same, then compare with PATH byte for byte
//! ```

use crate::receipt::committed;
use crate::Error;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

/// The receipt, relative to the program directory.
pub const DEFAULT_RECEIPT: &str = "receipts/isa-equiv.txt";
/// The largest receipt `check` reads; the real one is about 4 KiB.
pub const MAX_RECEIPT: u64 = 1 << 16;
/// The usage text.
pub const USAGE: &str = "usage: ingot4-warrant gen|check [--receipt PATH]";

/// Parse the arguments: the verb (`true` for `gen`) and the receipt path.
pub fn parse(args: &[String]) -> Result<(bool, PathBuf), Error> {
    let usage = || Error::Io(USAGE.to_string());
    let (verb, path) = match args {
        [verb] => (verb, PathBuf::from(DEFAULT_RECEIPT)),
        [verb, flag, path] if flag == "--receipt" => (verb, PathBuf::from(path)),
        _ => return Err(usage()),
    };
    if path.components().any(|c| c == Component::ParentDir) {
        return Err(Error::Io("the receipt path may not contain ..".into()));
    }
    match verb.as_str() {
        "gen" => Ok((true, path)),
        "check" => Ok((false, path)),
        _ => Err(usage()),
    }
}

/// Read a committed receipt: a regular file (not a symlink) of bounded size.
pub fn read(path: &Path) -> Result<String, Error> {
    let io = |e: std::io::Error| Error::Io(format!("{}: {e}", path.display()));
    let meta = std::fs::symlink_metadata(path).map_err(io)?;
    if !meta.is_file() || meta.len() > MAX_RECEIPT {
        return Err(Error::Io(format!(
            "{}: not a regular file of at most {MAX_RECEIPT} bytes",
            path.display()
        )));
    }
    std::fs::read_to_string(path).map_err(io)
}

/// Write through a new temporary file and a rename, so a link at the target is replaced and
/// never written through.
pub fn write(path: &Path, text: &str) -> Result<(), Error> {
    let io = |e: std::io::Error| Error::Io(format!("{}: {e}", path.display()));
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".tmp{}", std::process::id()));
    let tmp = PathBuf::from(name);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(io)?;
    let done = file
        .write_all(text.as_bytes())
        .and_then(|()| std::fs::rename(&tmp, path));
    if done.is_err() {
        // Best effort: the temporary is ours (create_new above).
        let _ = std::fs::remove_file(&tmp);
    }
    done.map_err(io)
}

/// Run one command, reporting to `out`.
pub fn run(args: &[String], out: &mut impl Write) -> Result<(), Error> {
    let (generate, path) = parse(args)?;
    let text = committed()?;
    if generate {
        write(&path, &text)?;
    } else if read(&path)? != text {
        return Err(Error::Refuted(format!(
            "{} is not what this build produces; run `ingot4-warrant gen`",
            path.display()
        )));
    }
    let io = |e: std::io::Error| Error::Io(format!("stdout: {e}"));
    write!(out, "{text}").map_err(io)
}
