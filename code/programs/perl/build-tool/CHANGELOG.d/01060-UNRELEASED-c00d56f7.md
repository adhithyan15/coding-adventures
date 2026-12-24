## Unreleased

- Test fix: `t/17-cargo-link-tables.t` normalises CRLF in the CLI's stderr before
  matching the `DEPENDENCY_SELF_EDGE` diagnostic with a `$`-anchored regex; on
  Windows, perl writes stderr in text mode, so the line ended in `\r`.

### Changed

- Source hashing now consults a complete installed language-specific input
  registry instead of a cross-language merged suffix list. Universal BUILD
  and root capability inputs, all seven registry roles, fixed-path precedence,
  exact generated-component pruning, and declared-source selection are tested
  against the seven package-local neutral cases. Source digests now frame
  canonical repository-relative UTF-8 paths and raw bytes with unsigned
  64-bit lengths; empty packages use the standard empty SHA-256 digest and
  unreadable selected files fail instead of disappearing from the hash.
  Declared-source matching now uses bounded segment-aware dynamic programming
  instead of a backtracking regex, and the native walk caps directories and
  inert links as well as regular files.
- `Makefile.PL` installs the byte-identical registry JSON beside the runtime
  modules; the deterministic sync command and registry digest test detect
  stale package data.
- Discovery now classifies OCaml package BUILD files; fixture-projected tests
  verify exact lowercase Dune `_build` pruning in both discovery and source
  collection while retaining `_Build` and `_build-example` directories.
- Pinned the existing exact lowercase `blib` pruning behavior with direct
  case-variant and near-name evidence now that the neutral generated-directory
  authority includes that Perl artifact.

### Added

- Supported Starlark targets now carry selected-BUILD `srcs` into an explicit
  declared-source hashing mode. Matching non-source files and the selected
  BUILD affect the fingerprint; empty declarations remain empty. Shell BUILD
  files retain extension mode, and malformed detected Starlark fails closed.
  This is a metadata bridge, not full source-registry or CLI-cache conformance.
- A pure graph and diff-selection core now consumes the exact eight graph and
  eleven diff-selection conformance fixtures. It provides canonical levels and
  closures, repository-boundary reverse indexing, exact BUILD-front handling,
  strict compiled Unicode-scalar globs, stable empty error results, and checked
  package, edge, path, glob, and 50-million-unit match-work ceilings without
  filesystem, Git, process, environment, or network authority.
- A pure bounded toolchain-detection adapter now independently consumes all 11
  language-neutral snapshots, including exact extra-CI declarations,
  platform BUILD precedence, affected and forced scheduling, complete fresh
  canonical boolean maps, stable unsupported diagnostics, and shared UTF-8
  byte, line, and aggregate ceilings without host or execution authority.
- The Windows BUILD front now installs test dependencies and runs the complete
  15-file Test2 suite, including the real UTF-8 CLI check and the process-free
  toolchain-declaration contract, instead of skipping the package.
- A pure orphan-crate snapshot validator independently consumes all four
  language-neutral fixtures. It applies component-wise ancestor BUILD
  coverage, fixed filename precedence, exact artifact filtering, portable NFC
  exemption paths, Unicode 17 full-fold identities, stale-ledger diagnostics,
  active `PENDING` counts, hostile-path redaction, and canonical portable
  ordering without gaining filesystem, Git, process, environment, or network
  authority.
- A pure tracked-artifact snapshot validator independently consumes all five
  language-neutral fixtures, including redacted portable-path failures,
  Unicode-scalar length and ordering, inert link metadata, Windows reserved
  basenames, and exact, case, nested, and Unicode-compatible `node_modules`
  aliases.
- Generated source-embedded Unicode 17.0.0 normalization, full default-fold,
  and full-uppercase tables keep validation independent of host Perl tables;
  the generator verifies the emitted module against every official vector.

### Fixed

- `DEPENDENCY_SELF_EDGE` diagnostics cut the manifest path at the **last**
  `code/packages/` or `code/programs/` pair (security review, round 2). The
  first match printed the checkout's own directory when the repository sits
  under a directory that itself holds such a pair; the self-edge tests now
  place the checkout under `code/packages/checkout/` to pin it.
- Cargo link-table security fixes. Inline values continuing onto later lines
  are joined in linear time: `_toml_bracket_scan` carries the bracket depth,
  the open string's delimiter and a pending escape from line to line (so a
  string left open at a line end still continues after the joining space),
  and the pieces are joined once, instead of rescanning the growing value
  for every appended line, which was quadratic. Quoted field and sub-table
  keys (`a = { "path" = "../a" }`, `'package' = "..."`) are read as the bare
  key, compared verbatim and case-sensitively, per the amended contract. A
  Cargo path entry that resolves to the crate itself is now a
  `CodingAdventures::BuildTool::DependencySelfEdgeError`
  (`DEPENDENCY_SELF_EDGE`, repository-relative manifest; the CLI exits 2)
  instead of a silently drawn self-loop. Tests: the 11 new one-shape cases
  (57, now with a row-count assert), a 20,000-line continuation, 100,000
  blank lines before the `[package]` name, self-edges by alias, by name and
  from a target table, and a real CLI exit-2 test.
- Rust resolution now follows the Cargo link-table contract: path
  dependencies count in `[dependencies]`, `[build-dependencies]`,
  `[build_dependencies]` and every `[target.<cfg>.…]` form of the three, in
  both the inline and the `[dependencies.<name>]` sub-table form, and in no
  other table. This implements
  the Rust line procedure of `code/specs/build-tool-conformance.md`, ported
  from the Go reference: headers are split into dotted-key segments outside
  strings (quoted cfgs stay one segment, table names compare case-sensitively,
  `[[...]]` and malformed headers end the table); comments are stripped
  outside strings; inline values whose arrays continue onto later lines are
  joined; `path` and `package` field keys must be exact and hold one non-empty
  string; names are ASCII-lowercased and deduplicated. Dev-dependencies (every
  form), `[patch]`, `[replace]`, `[workspace]` and registry entries add no
  edge.
- The old reader matched every `name = { ... path = ...` line in the whole
  manifest, so `[dev-dependencies]`, `[patch]` and `[workspace]` path
  entries drew edges, while sub-tables, quoted keys and `package` renames
  were missed. All of these now follow the contract.
- Tests: `t/17-cargo-link-tables.t` runs the 46 one-shape cases of the Go
  reference `TestCargoLinkDependencyNames`, a raw-byte BOM/CRLF manifest,
  duplicate collapse and the declared-name alias;
  `t/13-resolution-utf8.t` reads the shared
  `resolution-rust-field-aware.json` fixture. The reader returns the same
  dependency names as the Go reader for all 1,650 tracked `Cargo.toml`
  files.

- The emitted-Perl verifier requires an explicit reviewed Perl 5.38.2
  executable, uses taint mode with a minimal environment and no ambient Perl
  module paths, retains at most 8 KiB from each child stream, and unconditionally
  terminates the isolated process tree after every exit. Windows assigns the
  suspended child to a kill-on-close Job Object before resuming it; POSIX uses
  an isolated process group.
- Lua `.rockspec` dependency metadata now follows the shared strict UTF-8
  contract. Invalid bytes fail closed with the stable
  `METADATA_INVALID_UTF8` diagnostic and CLI exit code 2 without leaking host
  checkout paths. Version constraints are parsed without introducing manifest
  self-edges.

