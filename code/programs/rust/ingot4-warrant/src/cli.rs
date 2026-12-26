//! # `cli`: `gen` and `check`
//!
//! ```text
//!   ingot4-warrant gen      solve, check the certificates, write the receipt
//!   ingot4-warrant check    the same, then compare with the receipt byte for byte
//! ```
//!
//! There is no option to name a file: the binary reads and writes only
//! `receipts/isa-equiv.txt` of the program directory it was built from.

use crate::receipt::committed;
use crate::Error;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The program directory, fixed when the program is built.
pub const PROGRAM_DIR: &str = env!("CARGO_MANIFEST_DIR");
/// The receipt, relative to the program directory.
pub const RECEIPT: &str = "receipts/isa-equiv.txt";
/// The largest receipt `check` reads; the real one is about 6 KiB.
pub const MAX_RECEIPT: u64 = 1 << 16;
/// The usage text.
pub const USAGE: &str = "usage: ingot4-warrant gen|check";

fn usage() -> Error {
    Error::Io(USAGE.to_string())
}

/// The arguments as text. One that is not UTF-8 is a usage error, never a panic.
///
/// The items are the operating system's strings, as `std::env::args_os` yields them; they are
/// taken as `AsRef<Path>`, whose `to_str` is the UTF-8 test.
pub fn utf8(args: impl Iterator<Item = impl AsRef<Path>>) -> Result<Vec<String>, Error> {
    args.map(|a| a.as_ref().to_str().map(String::from).ok_or_else(usage))
        .collect()
}

/// Parse the arguments: the verb (`true` for `gen`).
pub fn parse(args: &[String]) -> Result<bool, Error> {
    match args {
        [verb] if verb == "gen" => Ok(true),
        [verb] if verb == "check" => Ok(false),
        _ => Err(usage()),
    }
}

/// The receipt's path, refused unless its directory is a real directory (a symlinked
/// `receipts/` would send the write elsewhere).
pub fn receipt_path(program_dir: &Path) -> Result<PathBuf, Error> {
    let path = program_dir.join(RECEIPT);
    let real = path
        .parent()
        .and_then(|dir| std::fs::symlink_metadata(dir).ok())
        .is_some_and(|m| m.is_dir());
    if real {
        Ok(path)
    } else {
        Err(Error::Io(format!(
            "{}: its directory is missing or is not a real directory",
            path.display()
        )))
    }
}

/// Is `opened` the file that `named` (taken without following links) described?
#[cfg(unix)]
fn same_file(named: &std::fs::Metadata, opened: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (named.dev(), named.ino()) == (opened.dev(), opened.ino())
}

/// Stable `std` exposes no file identity elsewhere; the type checks are what is left.
#[cfg(not(unix))]
fn same_file(_: &std::fs::Metadata, _: &std::fs::Metadata) -> bool {
    true
}

/// Read a receipt: a regular file, not a symlink, of bounded size.
///
/// ```text
///   symlink_metadata   the NAME is a regular file (also keeps us from opening a FIFO)
///   open, once         everything after this is asked of the handle
///   handle metadata    a regular file, and (unix) the same device and inode as the name had,
///                      so a link swapped in between is refused
///   take(MAX + 1)      the cap holds however large the file is or grows
/// ```
pub fn read(path: &Path) -> Result<String, Error> {
    let io = |e: std::io::Error| Error::Io(format!("{}: {e}", path.display()));
    let refused = || {
        Error::Io(format!(
            "{}: not a regular file of at most {MAX_RECEIPT} bytes",
            path.display()
        ))
    };
    let named = std::fs::symlink_metadata(path).map_err(io)?;
    if !named.is_file() {
        return Err(refused());
    }
    let file = std::fs::File::open(path).map_err(io)?;
    let opened = file.metadata().map_err(io)?;
    if !opened.is_file() || !same_file(&named, &opened) {
        return Err(refused());
    }
    let mut text = String::new();
    file.take(MAX_RECEIPT + 1)
        .read_to_string(&mut text)
        .map_err(io)?;
    if text.len() as u64 > MAX_RECEIPT {
        return Err(refused());
    }
    Ok(text)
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

/// Run one command on the receipt of the program in `program_dir`, reporting to `out`.
pub fn run_in(program_dir: &Path, args: &[String], out: &mut impl Write) -> Result<(), Error> {
    let generate = parse(args)?;
    let path = receipt_path(program_dir)?;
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

/// [`run_in`] on [`PROGRAM_DIR`]: what the binary does.
pub fn run(args: &[String], out: &mut impl Write) -> Result<(), Error> {
    run_in(Path::new(PROGRAM_DIR), args, out)
}
