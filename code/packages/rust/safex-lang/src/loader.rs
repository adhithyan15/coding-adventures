//! # Loading modules is a capability (SAFEX23 §7.3)
//!
//! The core never touches a file system or a network. A host hands it a
//! [`ModuleLoader`], and the loader is asked for **module names**, never for
//! paths:
//!
//! ```text
//!   source: use date from "acme/dates"
//!                               │
//!        core ── ModuleId ─────▶│ loader (the host's: memory, a directory, …)
//!             ◀── bytes ────────┘
//! ```
//!
//! ## The contract a loader must keep
//!
//! - Read **at most `max_bytes + 1`** bytes; answer [`LoadError::TooLarge`] if
//!   there are more. Never read a whole file and measure it afterwards.
//! - **Return without blocking indefinitely.** The core has no clock and no
//!   threads (those would be ambient authority), so it cannot time a loader
//!   out. A loader that can wait on something must bound the wait itself.
//! - Give no module for a name it does not hold: no fallback, no other source.
//!
//! The core checks what it can: it refuses more than `max_bytes`, asks for
//! each name **once** per compilation, and hashes the very buffer it parses.

use std::collections::BTreeMap;
use std::fmt;

/// The version of the standard library a lock records. There are no standard
/// modules yet.
pub const STD_VERSION: &str = "0";

/// The most bytes of one segment of a module name.
const MAX_SEGMENT: usize = 64;
/// The most segments of a module name.
const MAX_SEGMENTS: usize = 8;

/// A validated module name: `segment{/segment}`, each of `a-z 0-9 - _`
/// (SAFEX23 §7.2). It can only be made by [`ModuleId::parse`], so a loader
/// never sees `..`, a leading `/`, a drive, a URL, a NUL or a device name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModuleId(String);

impl ModuleId {
    /// Validate a name.
    ///
    /// # Errors
    ///
    /// What is wrong with it.
    pub fn parse(name: &str) -> Result<ModuleId, &'static str> {
        // Bound the work and the echo before looking closer.
        if name.len() > MAX_SEGMENTS * (MAX_SEGMENT + 1) {
            return Err("the name is too long");
        }
        let mut segments = 0;
        for segment in name.split('/') {
            segments += 1;
            if segment.is_empty() {
                return Err("an empty segment, or a leading or trailing `/`");
            }
            if segment.len() > MAX_SEGMENT {
                return Err("a segment is longer than 64 bytes");
            }
            if !segment
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            {
                return Err("only a-z, 0-9, `-`, `_` and `/` may appear");
            }
            if is_windows_device(segment) {
                return Err("a segment is a Windows device name");
            }
        }
        if segments > MAX_SEGMENTS {
            return Err("more than 8 segments");
        }
        Ok(ModuleId(name.to_owned()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Is it one of the standard library's? Those never reach a host loader.
    #[must_use]
    pub fn is_standard(&self) -> bool {
        self.0 == "std" || self.0.starts_with("std/")
    }
}

fn is_windows_device(segment: &str) -> bool {
    matches!(segment, "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|p| {
            segment
                .strip_prefix(p)
                .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
        })
}

impl fmt::Display for ModuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Why a loader gave no bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// There is no such module.
    NotFound,
    /// It holds more than `max_bytes`.
    TooLarge,
    /// It is one of several names for the same file (a hard link), so it may
    /// be a file from somewhere the loader was not given.
    HardLinked,
    /// It will not be read, and why.
    Refused(String),
}

/// The one capability the core declares: give me the bytes of a module.
pub trait ModuleLoader {
    /// At most `max_bytes` bytes of the module `id`. See the module
    /// documentation for the contract.
    ///
    /// # Errors
    ///
    /// [`LoadError`]. The compilation then fails; nothing else is tried.
    fn load(&self, id: &ModuleId, max_bytes: usize) -> Result<Vec<u8>, LoadError>;
}

/// Modules held in memory, for tests and for hosts that embed theirs.
#[derive(Clone, Debug, Default)]
pub struct MemoryLoader {
    modules: BTreeMap<ModuleId, Vec<u8>>,
}

impl MemoryLoader {
    /// No modules.
    #[must_use]
    pub fn new() -> Self {
        MemoryLoader::default()
    }

    /// Hold `bytes` as the module `name`, replacing any held before.
    ///
    /// # Errors
    ///
    /// An invalid name.
    pub fn insert(&mut self, name: &str, bytes: impl Into<Vec<u8>>) -> Result<(), &'static str> {
        self.modules.insert(ModuleId::parse(name)?, bytes.into());
        Ok(())
    }
}

impl ModuleLoader for MemoryLoader {
    fn load(&self, id: &ModuleId, max_bytes: usize) -> Result<Vec<u8>, LoadError> {
        match self.modules.get(id) {
            None => Err(LoadError::NotFound),
            Some(bytes) if bytes.len() > max_bytes => Err(LoadError::TooLarge),
            Some(bytes) => Ok(bytes.clone()),
        }
    }
}

/// A pinned module set (SAFEX23 §7.4): what every module must hash to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    /// The core the set was pinned with.
    pub core_version: String,
    /// The standard library it was pinned with.
    pub std_version: String,
    /// SHA-256 of each module's source bytes.
    pub modules: BTreeMap<ModuleId, [u8; 32]>,
}

impl Lock {
    /// An empty lock for this core.
    #[must_use]
    pub fn current() -> Self {
        Lock {
            core_version: env!("CARGO_PKG_VERSION").to_owned(),
            std_version: STD_VERSION.to_owned(),
            modules: BTreeMap::new(),
        }
    }

    /// Record the bytes `name` must have.
    ///
    /// # Errors
    ///
    /// An invalid name.
    pub fn pin(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        self.modules.insert(
            ModuleId::parse(name)?,
            coding_adventures_sha256::sha256(bytes),
        );
        Ok(())
    }
}

/// What a compilation may load from. The default loads nothing.
#[derive(Clone, Copy, Default)]
pub struct Modules<'a> {
    /// Where bytes come from. `None` refuses every import.
    pub loader: Option<&'a dyn ModuleLoader>,
    /// What they must be.
    pub lock: Option<&'a Lock>,
}

impl<'a> Modules<'a> {
    /// No modules: an import is an error.
    #[must_use]
    pub fn none() -> Self {
        Modules::default()
    }

    /// Modules from `loader`, unpinned.
    #[must_use]
    pub fn from_loader(loader: &'a dyn ModuleLoader) -> Self {
        Modules {
            loader: Some(loader),
            lock: None,
        }
    }

    /// Require every module to be what `lock` says.
    #[must_use]
    pub fn pinned(self, lock: &'a Lock) -> Self {
        Modules {
            lock: Some(lock),
            ..self
        }
    }
}

/// The budgets SAFEX23 §9 adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleLimits {
    /// Distinct modules loaded, the file being compiled not counted.
    pub max_modules: usize,
    /// Longest chain of imports.
    pub max_import_depth: usize,
    /// Source bytes of the file and every module together.
    pub max_total_source_bytes: usize,
    /// Longest chain of snippet uses. Capped at 32.
    pub max_use_depth: usize,
    /// Steps of one linked pattern, computed before it is built.
    pub max_inline_expansion: u64,
    /// Bytes of text and names in one linked pattern, computed likewise.
    pub max_inline_bytes: u64,
}

impl Default for ModuleLimits {
    fn default() -> Self {
        ModuleLimits {
            max_modules: 64,
            max_import_depth: 16,
            max_total_source_bytes: 256 * 1024,
            max_use_depth: 32,
            max_inline_expansion: 16 * 1024,
            max_inline_bytes: 1 << 20,
        }
    }
}
