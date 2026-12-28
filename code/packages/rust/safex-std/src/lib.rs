//! # safex-std: SafeX's built-ins (milestone M6)
//!
//! People keep rewriting the same few patterns: an IP address, a UUID, a date.
//! They get them wrong often enough to matter. This crate writes each one
//! **once**, in SafeX, from the standard that defines the format.
//!
//! A built-in is an ordinary SafeX [module](MODULES): text, compiled into this
//! crate with `include_str!`, holding `snippet`s. There is no special engine
//! support and no hand-written matcher behind any of them, so what `explain`
//! says about one is what runs.
//!
//! ```text
//!   your source:  use ipv4_address from "safex-std/ipv4"
//!                                 │
//!        safex-lang ── ModuleId ──▶ StdLoader ──▶ the embedded text
//!                                      │
//!                                      └── any other name ──▶ your loader,
//!                                          if you gave one
//! ```
//!
//! ## Why not `std/…`?
//!
//! SAFEX23 §7.2 reserves `std/` for modules built into the **core**, and the
//! core never asks a loader for one. These modules live outside the core, so
//! their names begin `safex-std/`.
//!
//! ## Use
//!
//! ```
//! use safex_lang::{compile_with, Modules, Options, Parameters};
//! use safex_std::StdLoader;
//!
//! let source = "\
//! use ipv4_address from \"safex-std/ipv4\"
//!
//! pattern peer:
//!     whole text
//!     capture address: ipv4_address
//!     \":\"
//!     capture port: between 1 and 5 of digit
//! ";
//! let library = StdLoader::new();
//! let pattern = compile_with(
//!     source,
//!     None,
//!     &Parameters::new(),
//!     &Options::default(),
//!     &Modules::from_loader(&library),
//! )
//! .unwrap();
//! assert!(pattern.is_match("192.0.2.1:443").unwrap());
//! assert!(!pattern.is_match("192.0.2.256:443").unwrap());
//! ```
//!
//! ## Lists
//!
//! A built-in that captures cannot be repeated (`SFX-CAP-002`). Each has a
//! variant without captures, `NAME_text`, that recognises the same texts:
//!
//! ```
//! use safex_lang::{compile_with, Modules, Options, Parameters};
//! use safex_std::StdLoader;
//!
//! let source = "\
//! use email_address_text from \"safex-std/email\"
//!
//! pattern recipients:
//!     whole text
//!     email_address_text, repeated, separated by \", \"
//! ";
//! let library = StdLoader::new();
//! let pattern = compile_with(
//!     source,
//!     None,
//!     &Parameters::new(),
//!     &Options::default(),
//!     &Modules::from_loader(&library),
//! )
//! .unwrap();
//! assert!(pattern.is_match("a@example.org, b@example.org").unwrap());
//! assert!(!pattern.is_match("a@example.org, ").unwrap());
//! ```
//!
//! **Splitting an accepted list is safe only when no item can hold the
//! separator, and the compiler does not guarantee to detect that one can.**
//! A quoted MIME value holds `,` and `;`, and a URL holds both. The README
//! and SAFEX22 §5.1 say which separators are safe for each variant.
//!
//! ## What a built-in checks, and what it does not
//!
//! Each one decides whether text **has the form** its standard gives. It does
//! not say that an address is reachable, that a mailbox exists or that a host
//! name resolves. Each module's comments state its limits.
//!
//! A snippet has no scope (SAFEX23 §2). Used in a `whole text` pattern it
//! validates a value. Used in a search, it finds the text of that form
//! wherever it starts, **including inside a longer run**: a search for an IPv4
//! address finds `56.1.1.1` inside `256.1.1.1`. Say what may surround it.
//!
//! ## Evidence
//!
//! Tested, not proved (SAFEX21 §12). The README has the table.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// Panics on untrusted input would be a denial of service (CWE-248).
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

// The README's examples are compiled and run as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

pub use safex_lang::CompiledPattern;
use safex_lang::{
    compile_with, Diagnostics, LoadError, Lock, ModuleId, ModuleLoader, Modules, Options,
    Parameters,
};

/// The first segment of every name this crate serves.
const PREFIX: &str = "safex-std/";

/// Declares [`MODULES`]: each name with the file that holds its text.
macro_rules! modules {
    ($($name:literal),* $(,)?) => {
        /// Every built-in module: its name and its SafeX source.
        pub const MODULES: &[(&str, &str)] = &[
            $((
                concat!("safex-std/", $name),
                include_str!(concat!("../modules/", $name, ".safex")),
            )),*
        ];
    };
}

modules![
    "ipv4", "uuid", "colour", "email", "rfc3339", "semver", "number", "hostname", "url", "mime"
];

/// One thing this library can validate: a public snippet of a module.
///
/// Only this crate makes them, and they are read through accessors, so that a
/// later version can record more about one without breaking a caller:
///
/// ```compile_fail
/// let _ = safex_std::BuiltIn {
///     name: "mine",
///     module: "safex-std/ipv4",
///     accepts: "anything",
/// };
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct BuiltIn {
    name: &'static str,
    module: &'static str,
    accepts: &'static str,
}

/// Every built-in.
///
/// Each one that captures, `NAME`, is followed by `NAME_text`: the same
/// language without the captures. A capturing snippet cannot be repeated
/// (`SFX-CAP-002`), so a list is written with `NAME_text`.
pub const BUILT_INS: &[BuiltIn] = &[
    BuiltIn::new(
        "ipv4_address",
        "safex-std/ipv4",
        "IPv4 in dotted decimal (RFC 3986 dec-octet)",
    ),
    BuiltIn::new(
        "uuid",
        "safex-std/uuid",
        "the RFC 9562 textual form, any version",
    ),
    BuiltIn::new(
        "versioned_uuid",
        "safex-std/uuid",
        "RFC 9562 variant, versions 1 to 8",
    ),
    BuiltIn::new(
        "hex_colour",
        "safex-std/colour",
        "CSS hex colour: #rgb, #rgba, #rrggbb or #rrggbbaa",
    ),
    BuiltIn::new(
        "email_address",
        "safex-std/email",
        "the WHATWG HTML valid email address",
    ),
    BuiltIn::new(
        "email_address_text",
        "safex-std/email",
        "email_address without captures, so it repeats",
    ),
    BuiltIn::new(
        "dot_atom_email_address",
        "safex-std/email",
        "the same, with an RFC 5322 dot-atom local part",
    ),
    BuiltIn::new(
        "dot_atom_email_address_text",
        "safex-std/email",
        "dot_atom_email_address without captures, so it repeats",
    ),
    BuiltIn::new(
        "full_date",
        "safex-std/rfc3339",
        "an RFC 3339 full-date that is on the calendar",
    ),
    BuiltIn::new(
        "full_date_text",
        "safex-std/rfc3339",
        "full_date without captures, so it repeats",
    ),
    BuiltIn::new("full_time", "safex-std/rfc3339", "an RFC 3339 full-time"),
    BuiltIn::new(
        "full_time_text",
        "safex-std/rfc3339",
        "full_time without captures, so it repeats",
    ),
    BuiltIn::new("date_time", "safex-std/rfc3339", "an RFC 3339 date-time"),
    BuiltIn::new(
        "date_time_text",
        "safex-std/rfc3339",
        "date_time without captures, so it repeats",
    ),
    BuiltIn::new(
        "semantic_version",
        "safex-std/semver",
        "a SemVer 2.0.0 version",
    ),
    BuiltIn::new(
        "semantic_version_text",
        "safex-std/semver",
        "semantic_version without captures, so it repeats",
    ),
    BuiltIn::new(
        "unsigned_integer",
        "safex-std/number",
        "0 or a number with no leading zero",
    ),
    BuiltIn::new(
        "integer",
        "safex-std/number",
        "an optionally negative integer",
    ),
    BuiltIn::new(
        "decimal_number",
        "safex-std/number",
        "an integer, a point and digits",
    ),
    BuiltIn::new("json_number", "safex-std/number", "a JSON number"),
    BuiltIn::new(
        "host_name",
        "safex-std/hostname",
        "an RFC 1123 host name, not an address, of at most 253 characters",
    ),
    BuiltIn::new(
        "http_url",
        "safex-std/url",
        "an absolute http or https URL (a stated subset of the URL Standard)",
    ),
    BuiltIn::new(
        "http_url_text",
        "safex-std/url",
        "http_url without captures, so it repeats",
    ),
    BuiltIn::new(
        "mime_type",
        "safex-std/mime",
        "a valid MIME type string (HTTP media-type)",
    ),
    BuiltIn::new(
        "mime_type_text",
        "safex-std/mime",
        "mime_type without captures, so it repeats",
    ),
];

impl BuiltIn {
    const fn new(name: &'static str, module: &'static str, accepts: &'static str) -> Self {
        BuiltIn {
            name,
            module,
            accepts,
        }
    }

    /// The snippet's name, unique across the library.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The module that exports it.
    #[must_use]
    pub const fn module(&self) -> &'static str {
        self.module
    }

    /// What it accepts, in a few words.
    #[must_use]
    pub const fn accepts(&self) -> &'static str {
        self.accepts
    }

    /// The built-in of this name.
    #[must_use]
    pub fn named(name: &str) -> Option<&'static BuiltIn> {
        BUILT_INS.iter().find(|b| b.name == name)
    }

    /// SafeX source for a pattern that accepts a whole text of this form. The
    /// snippet's captures are under `value`, for example `value.major`.
    #[must_use]
    pub fn whole_text_source(&self) -> String {
        format!(
            "use {name} from \"{module}\"\n\npattern built_in:\n    whole text\n    \
             capture value: {name}\n",
            name = self.name,
            module = self.module,
        )
    }

    /// [`Self::whole_text_source`], compiled with every module pinned.
    ///
    /// # Errors
    ///
    /// A budget in `options` too small for the pattern.
    pub fn compile(&self, options: &Options) -> Result<CompiledPattern, Diagnostics> {
        let library = StdLoader::new();
        let lock = lock();
        compile_with(
            &self.whole_text_source(),
            None,
            &Parameters::new(),
            options,
            &Modules::from_loader(&library).pinned(&lock),
        )
    }
}

/// The SafeX source of a built-in module.
#[must_use]
pub fn source(module: &str) -> Option<&'static str> {
    MODULES
        .iter()
        .find(|(name, _)| *name == module)
        .map(|&(_, text)| text)
}

/// Record in `lock` what every built-in module must hash to.
///
/// The hashes are of the text this build of the crate holds. A lock made here
/// therefore guards against a *different* loader answering with other text,
/// not against a changed build of this crate; a release that wants that keeps
/// the lock it made.
pub fn pin(lock: &mut Lock) {
    for (name, text) in MODULES {
        // Every name in the table is valid; a test checks each.
        let _ = lock.pin(name, text.as_bytes());
    }
}

/// A lock for the current core holding every built-in module.
#[must_use]
pub fn lock() -> Lock {
    let mut lock = Lock::current();
    pin(&mut lock);
    lock
}

/// Serves the built-in modules, and passes every other name to the loader the
/// caller injected, if any.
///
/// A `safex-std/` name is **never** passed on, known or not, so no other
/// loader can stand in for a built-in.
#[derive(Clone, Copy, Default)]
pub struct StdLoader<'a> {
    fallback: Option<&'a dyn ModuleLoader>,
}

impl<'a> StdLoader<'a> {
    /// The built-ins and nothing else.
    #[must_use]
    pub fn new() -> Self {
        StdLoader::default()
    }

    /// The built-ins, and `fallback` for every other name.
    #[must_use]
    pub fn with_fallback(fallback: &'a dyn ModuleLoader) -> Self {
        StdLoader {
            fallback: Some(fallback),
        }
    }
}

impl ModuleLoader for StdLoader<'_> {
    fn load(&self, id: &ModuleId, max_bytes: usize) -> Result<Vec<u8>, LoadError> {
        if id.as_str().starts_with(PREFIX) || id.as_str() == "safex-std" {
            return match source(id.as_str()) {
                None => Err(LoadError::NotFound),
                Some(text) if text.len() > max_bytes => Err(LoadError::TooLarge),
                Some(text) => Ok(text.as_bytes().to_vec()),
            };
        }
        match self.fallback {
            Some(other) => other.load(id, max_bytes),
            None => Err(LoadError::NotFound),
        }
    }
}
