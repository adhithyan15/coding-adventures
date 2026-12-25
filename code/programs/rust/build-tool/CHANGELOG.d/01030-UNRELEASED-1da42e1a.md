## [Unreleased]

### Added

- Add an authority-free Cargo trigger crate-closure resolver over immutable
  package, crate, Cargo-config, and exemption snapshots. It resolves exact
  lexical repository identities, nested and exempt orphan crates, root patch
  triggers, and transitive normal/build links; memoizes shared diamonds;
  rejects cycles and chains deeper than 16 crates; and returns at most 16,384
  sorted unique trigger relations without reading the host or running Cargo.
  Package membership uses compact interned bitsets and owner lookup uses a
  segment trie, preventing closure and path-by-package amplification.
- Add a process-free graph and diff-selection core that dynamically consumes
  all eight graph and twelve diff-selection neutral fixtures. It provides
  canonical all-or-error graph results, deterministic dependent and
  prerequisite closures, exact repository-boundary digest and reverse-index
  selection (including shared multi-consumers), Unicode-scalar strict-glob
  matching, and the operation-wide 50,000,000 work ceiling.
- Add a bounded, process-free Cargo test-trigger selection operation over
  caller-supplied inert values. It closes ordinary dependents, applies
  dev-dependency triggers exactly one hop outside the build graph, then closes
  prerequisites, with deterministic sorted output, stable fail-closed
  diagnostics, exact cardinality ceilings, six shared fixtures, and matching
  coverage through the established Go selection helpers.

### Changed

- Source hashing now follows the 27-component neutral generated-directory
  registry, pruning exact lowercase `blib` while retaining `Blib` and
  `blib-example` in both extension and declared-source modes.

### Fixed

- Cargo link-table security fixes. Inline values continuing onto later lines
  are joined in linear time: a `TomlBracketScanner` carries the bracket
  depth, open-string delimiter and pending escape from line to line instead
  of rescanning the growing value, which was quadratic. Quoted field and
  sub-table keys (`a = { "path" = "../a" }`, `'package' = "..."`) are read as
  the bare key, per the amended contract. Tests: 11 new one-shape cases (57),
  a 20 000-line continuation, and Cargo self-edges (already rejected as
  `DEPENDENCY_SELF_EDGE`) by alias, by name and from a target table.

- Rust resolution now reads path dependencies from `[build-dependencies]`,
  `[build_dependencies]` and every `[target.<cfg>.…]` form of the three link
  tables, not just the top-level `[dependencies]`, and reads the
  `[dependencies.<name>]` sub-table form. A change to a crate used only by a
  build script or on one target now rebuilds its dependents. This implements
  the Rust line procedure of `code/specs/build-tool-conformance.md` in place
  of the `toml` crate walk: headers are split into dotted-key segments outside
  strings (quoted cfgs stay one segment, table names compare case-sensitively,
  `[[...]]` and malformed headers end the table); comments are stripped
  outside strings; inline values whose arrays continue onto later lines are
  joined; `path` and `package` field keys must be exact and hold one
  non-empty string; names are ASCII-lowercased and deduplicated.
  Dev-dependencies (every form), `[patch]`, `[replace]`, `[workspace]` and
  registry entries add no edge.
- The old reader looked up every `[dependencies]` key, path or not, and
  ignored a `package` rename, so `os-kernel = { package =
  "os-kernel-simulator", ... }` drew an edge to `os-kernel`. Only path entries
  count now, named by their rename.
- A Rust crate is now also known by its directory name next to its declared
  `[package]` `name`, as the contract and the Go reference require (WASM
  wrappers stay known only by their declared name), and the duplicated
  `[package]` read is gone.
- Tests: the 46 one-shape cases of the Go reference
  `TestCargoLinkDependencyNames`, duplicate collapse, the directory and
  declared-name aliases, and the shared `resolution-rust-field-aware.json`
  fixture. The reader returns the same dependency names as the Go reader for
  all 1,650 tracked `Cargo.toml` files, and on the real repository the forced
  graph gains 140 Rust/WASM edges and loses that one, after which its edges
  into Rust and WASM packages equal the Go tool's (bar one TypeScript edge Go
  draws from its cross-language resolution, which this tool does not have).
- `resolution-rust-field-aware` now also seeds this front (reader R) in
  `code/specs/ci-gate-registry.md` and the Go build tool's routing map.

- Accept portable strict-glob `?` as exactly one Unicode scalar and preserve
  DIFF-specific invalid and duplicate package diagnostics.
- Replace quadratic package-root collision and package-by-path scans with
  segment-ordered validation and an allocation-free bounded changed-path
  index.
- Validate glob declarations one at a time, cache only scalar work factors,
  and lazily compile one pattern across its candidate paths after exact
  50,000,000-unit preflight instead of retaining every compiled token tree.
- Validate `generated_component` presence and string type exactly, and expand
  repository-boundary consumers only for changed shared inputs rather than
  eagerly materializing the full input-by-package reverse product.
- Charge exact first-seen glob declaration bytes against a 4 MiB ceiling even
  with zero changed paths, and bound slash-prefix changed-path and relevant
  descendant-boundary package-root classification to 50,000,000 work units
  after boundary digest and schema validation.
- Preserve exact-root precedence over descendant exclusions while indexing
  large relevant boundary exclusion sets.

