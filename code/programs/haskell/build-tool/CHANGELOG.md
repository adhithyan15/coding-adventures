# Changelog

All notable changes to this package will be documented in this file.

## Unreleased - raw change paths from git

- The revisions are closed with `--`, so files committed under the same names as the revisions can no longer make `git diff` refuse to answer.
- Change detection now reads `git diff --no-renames --name-only -z`, so paths arrive as raw, NUL-terminated bytes. Before, git C-quoted any path holding non-ASCII bytes, `"`, `\` or a control character; the quoted text matched no package prefix and the owning package was silently not selected (#20999).
- A rename now lists its old path as well as its new one, so the package a file left is rebuilt too.
- Working-tree and untracked paths are read NUL-terminated too.

## Unreleased - BUILD-001 registry update

- Source-input registry and repository boundary updated for BUILD-001 (generated wasm artifacts are built, not committed): `code/packages/rust/engram-wasm/pkg/engram_engine.wasm` is no longer an exact package input of `rust-engram-wasm-build-inputs`, and `visicalc-html/vendor/spreadsheet-engine-wasm.js` is no longer a cross-package input of the Deno VisiCalc boundary. Registry digest is now `8f3d9ee3...`, boundary digest `ec516870... (combined with the #19050 TypeScript boundary sync)`.

## [Unreleased]

### Fixed

- The Darwin BUILD now runs Cabal with the Command Line Tools developer dir
  (`DEVELOPER_DIR=/Library/Developer/CommandLineTools`), so GHC 9.4.8's CLT SDK
  sysroot gets the matching linker on macOS CI with Command Line Tools 27.

### Changed

- Cargo link-table security fixes. Inline values continuing onto later lines
  are joined in linear time: the bracket scanner's state (depth, open string,
  pending escape) is carried from line to line instead of rescanning the
  growing value, which was quadratic. Candidate names are de-duplicated with
  `Data.Set` instead of `nub`. Quoted field and sub-table keys
  (`a = { "path" = "../a" }`, `'package' = "..."`) are read as the bare key,
  per the amended contract. A Cargo path entry that resolves to the crate
  itself is now `DEPENDENCY_SELF_EDGE` (exported `DependencySelfEdgeError`,
  exit status 2) instead of being dropped. 11 new one-shape Hspec examples
  (57), plus linear-time, de-duplication and self-edge examples.

- Rust resolution now reads path dependencies from `[build-dependencies]`,
  `[build_dependencies]` and every `[target.<cfg>.…]` form of the three link
  tables, not just the top-level `[dependencies]`, and reads the
  `[dependencies.<name>]` sub-table form. Headers are split into dotted-key
  segments outside strings, so quoted cfgs with dots, commas and `=` stay one
  segment; table names compare case-sensitively; inline values whose arrays
  continue onto later lines are joined; `path` and `package` field keys must
  be exact. This follows the corrected conformance contract and matches the
  Go reader on every tracked `Cargo.toml`. `rustDependencyTokens` is exported
  and covered by 46 one-shape Hspec examples.

- Classify discovery language and package/program identity from the configured
  code-root bucket, preserving basename case and rejecting borrowed ancestor or
  later language names. Exclude the leading specification subtree before BUILD
  reads and reuse all 27 embedded generated-directory components with exact
  case-sensitive matching. Keep the public structural `inferLanguage` helper.

- Exclude the exact Dune `_build` component during package discovery while
  retaining `_Build` and `_build-example`; pin all four OCaml package BUILD
  records from the shared language-registry fixture through Hspec.

- Regenerated the embedded source-input registry for the exact lowercase
  `blib` exclusion and advanced the canonical registry digest.

### Added

- A full native consumer of the shared 29-file/25-package discovery registry,
  alongside the retained narrow Dune consumer. Supplemental Hspec regressions
  cover all 23 language buckets, same-basename package/program pairs, every
  generated component and separate near-case source branch, checkout ancestry,
  exact unknown buckets, sorted output and bounded inert fixture materialization.

- A typed, process-free graph and diff-selection core consuming the exact
  eight graph and twelve diff-selection neutral fixtures through Hspec, with
  canonical levels and closures, portable source-glob matching, checked
  repository-boundary digest and shared-input fanout, deterministic structural
  diagnostics, and the 50,000,000-unit Unicode-scalar match-work ceiling.

- Extended the embedded source-input registry and neutral fixture coverage with
  the two exact TypeScript site roots and their 13 reviewed authored inputs;
  live hashing now maps their legacy `unknown/*` graph identities to the exact
  TypeScript profile only relative to the discovered Git repository root, while
  nested suffixes, unregistered sites, and foreign resources stay closed.

- A pure bounded `ToolchainDetection.evaluateToolchainSnapshot` API that
  independently consumes all 11 neutral extra-CI-toolchain cases, including
  platform BUILD precedence, exact declaration grammar, scheduling, forced
  toolchains, deterministic diagnostics, and byte, line, and aggregate limits.
- A pure orphan-crate snapshot validator consuming all four shared neutral
  cases, with exact artifact filtering, direct and ancestor BUILD coverage,
  empty-BUILD diagnostics, reasoned exemption validation and stale cleanup,
  active PENDING counts, hostile-path redaction, pinned Unicode 17 duplicate
  identities and reserved basenames, and canonical deterministic diagnostics.
- A pure tracked-artifact snapshot validator consuming all five shared neutral
  cases, with hostile-path redaction, scalar-bounded and scalar-ordered
  diagnostics, exact problem precedence, inert entry metadata, and pinned
  Unicode 17 alias and Windows-reserved-basename handling.
- Generated, source-embedded Unicode 17.0.0 NFC, NFKC, full-fold, NFKC-fold,
  and full-uppercase tables plus the Unicode License v3 notice and a required
  isolated GHC 9.4.8 official-vector CI check.
- Shared valid and invalid Lua rockspec fixture coverage, typed
  `METADATA_INVALID_UTF8` diagnostics, representative malformed-sequence
  checks, literal U+FFFD coverage, and front-door exit-code validation.
- A generated source-embedded projection of the complete checked language
  source-input registry, with independent full-value and canonical-digest
  verification plus production-selector coverage for every package-local
  neutral fixture, both collection modes, all selector roles, and OCaml.
- Portable Hashing v1 package digests over raw bytes and repository-relative
  UTF-8 paths, including fixed single- and multi-file oracles, rename
  sensitivity, empty-package behavior, binary input, and 8 KiB boundaries.
- Closed portable path, character-class glob, topology, registry, language,
  candidate, selected-input, per-file, package-byte, and declared-match-work
  validation with stable redacted front-door failures.
- Shared Lua resolution fixtures for authoritative dependency tables, genuine
  cycles, selected BUILD dependency metadata, qualified program identities,
  and package/program alias precedence.
- Shared Cabal resolution coverage for inline and multiline `build-depends`
  fields plus misleading package names in metadata, options, and comments.
- Haskell consumption of the shared Python dependency diamond plus a PEP 621
  field-boundary and distribution-name normalization fixture.
- Shared Rust field-boundary coverage for top-level Cargo path dependencies,
  package renames, and representative non-authoritative tables.
- Shared Ruby field-boundary coverage for runtime dependency synonyms,
  declared gem aliases, quote forms, optional parentheses, and representative
  non-authoritative fields and calls.
- Shared Perl field-boundary coverage for top-level runtime requirements,
  module and distribution aliases, phase-block exclusions, quote forms,
  optional versions, and non-authoritative `Makefile.PL` fields.
- Shared Swift field-boundary coverage for local package path declarations,
  directory aliases, comments, external URLs, and unrelated package, product,
  and target metadata.
- Shared Go field-boundary coverage for single and block `require` directives,
  indirect requirements, comments, and replace-only local module aliases.
- Shared Elixir field-boundary coverage for direct, block, and shorthand
  dependency lists, multiline local path tuples, comments, project metadata,
  lockfiles, and non-path dependencies.
- First-class Dart discovery plus shared `pubspec.yaml` field-boundary coverage
  for root dependency maps, declared package aliases, nested source options,
  overrides, comments, and unrelated metadata.
- Shared Java and Kotlin Gradle field-boundary coverage for direct and nested
  relative composite-build paths, comments, strings, absolute paths,
  build-script coordinates, cross-lane targets, and unknown targets.
- Shared C#, F#, and cross-language .NET field-boundary coverage for exact root
  project paths, portable separators, XML decoys, MSBuild dynamic paths,
  nested projects, and unknown targets.
- Shared TypeScript field-boundary coverage for root runtime and development
  dependency objects, exact top-level package-name aliases, single-line
  tables, and representative peer, optional, script, nested, and name decoys.

### Changed

- Suppress ambiguous multi-Cabal metadata and duplicate Dart manifest-name
  aliases without dropping their discovered package nodes or Haskell directory
  aliases, matching the shared resolver contract under forced builds.
- Read rockspecs as raw bytes and decode strict UTF-8 before dependency
  resolution, with repository-relative diagnostics and no checkout-root leak.
- Force existing lazy text reads to EOF before parsing so Windows file handles
  close deterministically after discovery and validation.
- Replace Git SHA-1 and the non-cryptographic fallback with the local
  `sha256 ==0.2.*` incremental API, exact uint64-BE Hashing v1 frames, and
  bounded 8 KiB reads while preserving raw source bytes.
- Exercise the Haskell build tool from `BUILD_windows` whenever Cabal is
  available instead of unconditionally skipping the package, and run both
  BUILD fronts with optimization so the SHA-256 allocation gate executes.
- Resolve Elixir dependencies only from local `path:` tuples in authoritative
  `deps:` lists instead of tokenizing the complete `mix.exs` and `mix.lock`.
- Discover Dart packages and programs, hash `pubspec.yaml` and `.dart` inputs,
  register exact root `name:` aliases, and resolve only direct keys under root
  `dependencies:` and `dev_dependencies:` maps.
- Resolve Java and Kotlin edges only from comment-aware `includeBuild("...")`
  calls in root `settings.gradle.kts`, matching normalized relative targets to
  exact same-lane package roots without following or reading those paths, and
  hash Java/Kotlin source plus Gradle settings/build inputs.
- Resolve C#, F#, and shared .NET edges only from literal `Include` attributes
  on unqualified `ProjectReference` elements in root project files, matching
  lexically normalized paths to exact project aliases across the shared .NET
  scope without opening referenced files.
- Parse TypeScript `package.json` with Aeson, register only its exact root
  top-level `name`, and resolve only direct keys of root `dependencies` and
  `devDependencies` objects instead of tokenizing the complete manifest.
- Resolve Lua edges only from quoted values in the rockspec `dependencies`
  table, merge qualified `# build-tool: deps=` entries from the selected BUILD
  file, preserve program identity segments, and prefer package aliases over
  same-basename program aliases.
- Resolve Haskell package edges only from Cabal `build-depends` fields across
  stanzas, ignoring comments and every non-authoritative manifest field.
- Resolve Python edges only from PEP 621 `[project].dependencies`, with PEP 503
  case and separator normalization before internal-package lookup.
- Resolve Rust edges only from inline path dependencies in Cargo's top-level
  `[dependencies]` table, honoring `package` renames before alias lookup.
- Resolve Ruby edges only from `add_dependency` and
  `add_runtime_dependency` calls on the gem specification receiver, ignoring
  development dependencies, metadata, comments, and unrelated text.
- Resolve Perl edges only from top-level root `cpanfile` `requires`
  declarations, ignoring test and other phase blocks plus `Makefile.PL`
  dependency tables, while registering exact declared module names and
  current and legacy distribution aliases.
- Resolve Swift edges only from relative `.package(path: "...")`
  declarations, using the final directory component and ignoring line and
  nested block comments plus unrelated Swift strings and initializer fields.
- Make the Go resolver apply the same comment-aware Swift manifest boundary
  instead of accepting a `.package(path:)` example inside a block comment.
- Resolve Go edges only from single-line `require` directives and `require`
  blocks, ignoring module metadata, comments, and `replace`, `exclude`, and
  `retract` directives.
- Declare aes-modes' now-authoritative local AES prerequisite in its portable
  BUILD recipe so standalone build validation remains correct.

## [0.1.0] - 2026-04-05

### Added

- Initial package scaffolding generated by scaffold-generator
