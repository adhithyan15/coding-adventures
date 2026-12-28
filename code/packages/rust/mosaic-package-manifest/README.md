# mosaic-package-manifest

Parser and validator for `mosaic-package.toml` manifests as defined in
**UI29 §4.1 / §4.2** (Mosaic Primitive Kernel — package manifest shape).

A `mosaic-package.toml` manifest answers exactly one question:

> *What does a Mosaic package declare to the kernel and to other packages?*

It answers with core sections plus optional package resources:

| Section          | What it carries                                                         |
|------------------|-------------------------------------------------------------------------|
| `[package]`      | name (kebab-case), strict SemVer version, free-text description, SPDX license |
| `[components]`   | `exports = [...]` — PascalCase component names this package publishes   |
| `[dependencies]` | map from kebab-case package name to a version requirement (see below)   |
| `[styles]`       | optional package-relative schema-v1 token palette                       |
| `[app]`          | optional paired initial desktop-window width and height                 |
| `[host_assets]`  | optional per-backend files copied into generated project shells          |
| `[kernel]`       | `version = "1"` — primitive-kernel ABI this package targets             |

It also has `[host_effects]` (per-backend effect handlers, UI47).

## The schema is closed

Any table or key not in UI29 §4.2.1 is an error. It is never skipped: a
skipped key is how a typo ships.

```text
the manifest's top level has no table `[dependancies]`; did you mean `[dependencies]`?
`[package]` has no key `licence`; did you mean `license`?
`[components]` has no key `license`; its keys are `exports`
```

The `backend` of a `[[host_assets.*]]` or `[[host_effects.*]]` entry is
closed too:

```text
`[[host_assets.files]]` has no backend `reakt`; did you mean `react`?
```

It is one of `BACKENDS` (`react`, `electron`, `swiftui`, `qt`,
`webcomponent`, `html`, `xaml`, `flutter`, `compose`). `host_effects` also
takes `compose-android`, and `host_assets.files` also takes `*`. The list is
in `src/backends.rs`; tests pin it to UI29 §4.2.1 and, in the artifact
builder, to `Backend::ALL`.

A suggestion is offered within edit distance `max(1, len/3)` (a swap of two
neighbours counts as one). A table written as an array (`kernel = ["1"]`) is
refused, nesting (brackets, braces and the dots of dotted keys together) is
limited to 16 and a dotted key to 4 parts, and no error message is longer
than 1024 bytes, as `Display` or as `Debug`. Neither carries a control,
format, line-separator or paragraph-separator character raw, and every value
quoted in a message has its backticks escaped. Every message is one line: a
TOML syntax error gives line, column, the reason and the offending line,
quoted. The TOML reader's own rendering is not used, because it prints
decoded keys, and a key can hold newlines.

`parse_path` reads at most `MAX_MANIFEST_BYTES` (256 KiB; the largest real
manifest is about 6 KB) and one byte, then refuses with `FileTooLarge`.
`parse` takes text the caller already holds and has no such limit.

`parse_path` reads only a regular file (or a link to one); anything else is
`NotARegularFile`. The path is checked before it is opened, so a named pipe
with no writer is refused and not waited for, and the open handle is checked
again. On Linux, Android and Apple targets named in `src/open.rs` the open
also passes `O_NONBLOCK`, so a pipe swapped in between the check and the open
does not block either. Known gap: on other targets that one race still can.

The key list and the rule are in `src/schema.rs`, apart from the TOML reader,
and a test compares the list with the spec's table. To add a key: add it to
UI29 §4.2.1, then to `SCHEMA`, then to the `Raw*` struct.

## Worked example

```toml
[package]
name = "mosaic-pkg-grid"
version = "0.1.0"
description = "Spreadsheet-style data grid built on UI29 kernel primitives"
license = "MIT OR Apache-2.0"

[components]
exports = ["Grid", "Cell", "Column"]

[dependencies]
# empty for this one

[styles]
token_palette = "tokens/grid.json"

[app]
initial-window-width = 1280
initial-window-height = 900

[host_assets]
files = [
  { backend = "react", source = "host/web/grid-host.ts", target = "src/grid-host.ts" },
]

[kernel]
version = "1"
```

```rust
use mosaic_package_manifest::parse;

let pkg = parse(SRC).expect("manifest invalid");
assert_eq!(pkg.package.name, "mosaic-pkg-grid");
assert_eq!(pkg.components.exports, ["Grid", "Cell", "Column"]);
assert_eq!(pkg.kernel.version, "1");
```

## Validation rules

| Field                    | Rule                                                         |
|--------------------------|--------------------------------------------------------------|
| `package.name`           | `^[a-z][a-z0-9]*(-[a-z][a-z0-9]*)*$` (kebab-case), at most `MAX_PACKAGE_NAME_BYTES` (214) |
| `package.version`        | strict SemVer 2.0.0, no build metadata (`Version::parse`)     |
| `package.description`    | non-empty string                                              |
| `package.license`        | non-empty string (SPDX id recommended)                        |
| `components.exports[]`   | `^[A-Z][a-zA-Z0-9]*$` (PascalCase)                            |
| `dependencies.<name>`    | name = kebab-case, at most 214 bytes; value = `X.Y.Z` (caret) or `=X.Y.Z` (exact) |
| `styles.token_palette`    | optional portable package-relative path ending in `.json`      |
| `app.initial-window-*`    | optional paired integers from 1 through 2,147,483,647 logical pixels |
| `host_assets.files[]`    | optional `{ backend, source, target }` strings                 |
| `host_*[].backend`       | a name from the closed roster above                           |
| `kernel.version`         | exactly `"1"` (kernel ABI v1)                                 |

## Version requirements

A `[dependencies]` value is a requirement the resolver checks against the
dependency's `[package].version` (mosaic-package-publishing-v1 §7.4). v1
has exactly two forms, both Cargo-compatible:

| Written     | Kind  | Means               | Matches          |
|-------------|-------|---------------------|------------------|
| `"1.2.3"`   | caret | `>=1.2.3, <2.0.0`   | 1.2.3, 1.9.0     |
| `"0.16.0"`  | caret | `>=0.16.0, <0.17.0` | 0.16.0, 0.16.3   |
| `"0.0.3"`   | caret | `>=0.0.3, <0.0.4`   | 0.0.3 only       |
| `"=0.16.0"` | exact | `=0.16.0`           | 0.16.0 only      |

`~`, `^`, `>=`, `<`, `*`, `1.x`, partial versions (`1.2`) and ranges are
refused at parse with `UnsupportedVersionRequirement`. A pre-release
(`1.0.0-rc.1`) matches only a requirement that names a pre-release of the
same `major.minor.patch`.

```rust
use mosaic_package_manifest::{Version, VersionReq};

let req = VersionReq::parse("0.16.0").unwrap();
assert!(req.matches(&Version::parse("0.16.3").unwrap()));
assert!(!req.matches(&Version::parse("0.17.0").unwrap()));
assert_eq!(req.range(), ">=0.16.0, <0.17.0");
```

`MosaicPackage::dependencies` still maps each name to the requirement
*text* as written; `VersionReq::parse` on a value from a parsed manifest
cannot fail.

## Error model

```rust
pub enum ManifestError {
    NotARegularFile,
    FileTooLarge { limit: usize },
    TomlSyntax(String),
    TooDeeplyNested { limit: usize },
    DottedKeyTooLong { limit: usize },
    UnknownKey { table: String, key: String, suggestion: Option<String> },
    NotATable { table: String, array: bool },
    UnknownBackend { table: String, backend: String, suggestion: Option<String> },
    MissingField { section: String, field: String },
    InvalidPackageName(String),
    InvalidComponentName(String),
    InvalidKernelVersion(String),
    InvalidSemverString(String),
    UnsupportedVersionRequirement { dependency: String, requirement: String },
    InvalidStylePath(String),
    // … plus the [styles], [app] and [host_*] variants listed in lib.rs
}
```

The error model is deliberately *structural*, not interpretive:
the parser does not check that the package name is meaningful,
only that it is well-formed; it does not check that the license
is a real SPDX identifier, only that it is non-empty.  Semantic
validation (does this dependency exist? does the kernel ABI v1
actually support these primitives?) belongs to the kernel
loader, not to the manifest parser.  The one exception is a
dependency's version requirement: the parser accepts only the forms
the resolver can evaluate, so an unevaluable requirement fails here
instead of being silently ignored later.

## Public API

```rust
pub fn parse(toml_source: &str) -> Result<MosaicPackage, ManifestError>;
pub fn parse_path(path: &Path)   -> Result<MosaicPackage, ManifestError>;

pub struct Version { major, minor, patch, pre }   // Version::parse, Ord
pub enum VersionReq { Caret(Version), Exact(Version) }
impl VersionReq { fn parse(&str); fn matches(&Version); fn range() }
```

## Where it fits in UI29

```
mosaic-package.toml          ← this crate parses these
       │  parse()
       ▼
MosaicPackage                 (validated manifest IR)
       │  consumed by
       ▼
mosaic primitive-kernel loader     (resolves dependencies, links components)
```

## Design principles

1. **Manifest = contract.** The manifest is what the kernel reads first;
   it must be trivially machine-parseable and never ambiguous.
2. **Structural validation only.** Reject things that are *shaped* wrong,
   not things that are *meant* wrong.
3. **One error per cause.** Each variant of `ManifestError` corresponds to
   exactly one kind of mistake the author made.
4. **Small direct deps.** This crate uses `serde`, `toml`, and the local
   `regex-engine` for bounded manifest shape checks. The third-party `regex`
   crate remains a dev-only oracle; nothing in the Mosaic stack reaches into
   the manifest crate for anything beyond loading manifests.
