//! The two things the gate needs from a host, as narrow interfaces.
//!
//! The library never opens a file or runs a program. The caller decides what
//! it may see (a test hands it a map in memory; the command line tool hands it
//! one directory), and every way that can go wrong is a value, so the gate can
//! turn it into a diagnostic instead of a pass.

/// Why a file could not be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    NotFound,
    /// Longer than the limit the caller asked for.
    TooLarge,
    /// Any other failure: permissions, an I/O error part way, not a file.
    Unreadable,
}

impl ReadError {
    pub fn describe(self) -> &'static str {
        match self {
            ReadError::NotFound => "no such file",
            ReadError::TooLarge => "file is larger than the limit",
            ReadError::Unreadable => "file could not be read",
        }
    }
}

/// One directory entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
}

/// A read-only tree of files. Paths are relative, `/`-separated and never
/// escape the root the implementation was given.
pub trait SourceTree {
    /// The whole file, refusing to take more than `max` bytes of it.
    fn read(&self, path: &str, max: usize) -> Result<Vec<u8>, ReadError>;
    /// What is directly inside `dir`, in any order.
    fn list(&self, dir: &str) -> Result<Vec<Entry>, ReadError>;
}

/// Why the base revision could not be consulted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseError(pub String);

/// The package as it was at the merge base, which is what the `missing` list
/// may only shrink from.
pub trait BaseRevision {
    /// The manifest of the package in `package_dir` at the merge base, or
    /// `None` when the package did not exist there.
    fn manifest(&self, package_dir: &str) -> Result<Option<String>, BaseError>;
}

/// Join two relative paths.
pub fn join(dir: &str, name: &str) -> String {
    match dir.trim_end_matches('/') {
        "" | "." => name.to_string(),
        dir => format!("{dir}/{name}"),
    }
}

/// Read a file that must be UTF-8, mapping every failure to a sentence.
pub fn read_text(tree: &dyn SourceTree, path: &str, max: usize) -> Result<String, String> {
    let bytes = tree.read(path, max).map_err(|e| e.describe().to_string())?;
    // A tree that hands back more than it was asked for is not trusted.
    if bytes.len() > max {
        return Err(ReadError::TooLarge.describe().to_string());
    }
    String::from_utf8(bytes).map_err(|_| "file is not valid UTF-8".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_handles_the_root() {
        assert_eq!(join("", "a"), "a");
        assert_eq!(join(".", "a"), "a");
        assert_eq!(join("x/", "a"), "x/a");
    }
}
