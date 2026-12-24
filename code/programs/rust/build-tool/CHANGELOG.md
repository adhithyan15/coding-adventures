# Changelog

All notable changes to the Rust build tool will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## Unreleased - grafts tests cannot pass without an attack (#22526)

Test-only; no production code changed.

- The fixtures and negative controls remove the variables that redirect git
  (`GIT_GRAFT_FILE`, `GIT_NO_REPLACE_OBJECTS`, `GIT_REPLACE_REF_BASE`,
  `GIT_DIR`, `GIT_COMMON_DIR`, `GIT_OBJECT_DIRECTORY`,
  `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_INDEX_FILE`, `GIT_WORK_TREE`,
  `GIT_SHALLOW_FILE`) from their environment. An inherited `GIT_GRAFT_FILE` disarmed the graft,
  and the grafts tests then passed with no negative control.
- The CLI under test starts without them too, and the unit forgery tests
  require `GIT_GRAFT_FILE` and `GIT_NO_REPLACE_OBJECTS` to be unset, so an
  inherited value cannot stand in for a missing defence.
- A graft that git did not apply is now a failure, not a warning.
  `BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS=1` opts out for a git without grafts.
- The unit test requires its `rev-list --parents` probe to succeed.
- New `replace_refs_cannot_hide_committed_changes`: the unit-level twin with
  `git replace --graft`, whose negative control always runs.

## Unreleased - portable hardened-git tests (#22497)

The hardened-git tests from #21847 failed in the daily cross-OS full build
on both Windows and macOS. No production code changed.

- **Windows: the test crate compiles again.** Eight test items were used
  only by `#[cfg(unix)]` tests, so `-D warnings` rejected them as dead code
  and no build-tool test ran on Windows. `Hostile::tripped`,
  `Hostile::mkfifo`, `FETCH_REFUSED`, `failed_on_missing` and
  `partial_clone_with_trapped_upload_pack` serve only tests whose trap is a
  POSIX shell script or a FIFO, so they now carry `#[cfg(unix)]` with that
  reason beside them. `get_changed_files_within`,
  `analyze_ci_workflow_changes_within` and `DIFF_TIMEOUT` gained a test that
  runs everywhere, `bounded_entry_points_answer_in_full_when_nothing_blocks`.
  It checks that the bounded entry points give the full answer, not the
  timeout answer, when nothing blocks.
- **macOS: the grafts fixtures are acyclic.** Both grafts tests wrote one
  graft line, `base X`, where X's real parent is base. That made base and X
  each other's ancestors, and git's date-ordered merge-base walk then
  answered by which second each commit landed in. On the macOS runner the
  CLI test's negative control saw both packages and failed. X is now also
  given a parent (base's parent in the unit test, none in the CLI test), so
  the forged history is a DAG and the attack works whatever the dates are.
  Each test first checks that the graft file is well formed. It then asks
  git which parents base now has, and requires the negative control to be
  fooled whenever the graft took. If a git is built without grafts, the
  test prints a warning after checking the hardened answer.
- **New: `replace_refs_cannot_hide_a_changed_package`.** This test makes the
  same forgery with `git replace --graft`, which every supported git
  honours. Its negative control is always required, so on every host the
  CLI is shown to defeat a forged-ancestry attack. That attack is what
  `GIT_NO_REPLACE_OBJECTS=1` defends against.

## Unreleased - hardened git invocations (#21847)

Ports the reviewed Go, Python, Ruby and TypeScript design. Every git
command the build tool runs now goes through one module, `src/gitexec.rs`.

- **Nothing in the repository can make git start a program.** Every call
  passes `--no-pager --work-tree=.` and turns off `core.fsmonitor`,
  `core.hooksPath`, `core.alternateRefsCommand`, `credential.helper`,
  `core.askPass` and `core.commitGraph` (and silences
  `advice.graftFileDeprecated`). Diffs add `--no-ext-diff --no-textconv --submodule=short
  --ignore-submodules=none --no-color --text --no-relative
  --inter-hunk-context=0`. The environment sets `GIT_NO_LAZY_FETCH=1`, an
  empty `GIT_ALLOW_PROTOCOL`, `GIT_TERMINAL_PROMPT=0`,
  `GIT_OPTIONAL_LOCKS=0`, `GIT_NO_REPLACE_OBJECTS=1`,
  `GIT_GRAFT_FILE=/dev/null` and `GIT_TEST_COMMIT_GRAPH=0`, and stdin is the
  null device. A missing
  object is never fetched, over any transport: repository config would
  choose where the fetch goes and which `http.*` settings it uses.
- **Repository config cannot reshape what the diff says.** `color.diff`,
  a `-diff` attribute, `core.worktree` with `diff.relative`,
  `diff.interHunkContext` (which fuses a toolchain-line hunk with a nearby
  shared `run:` edit), `.git/info/grafts` (which moves the merge base
  past committed changes) and a forged `.git/objects/info/commit-graph`
  (git takes a commit's tree from it without checking its checksum) each
  made a diff answer "nothing shared changed". Each now has a real-git test
  with a negative control. These cover repository config and info files;
  someone who can rewrite `.git` outright can still make a diff say less,
  though git still starts no program and fetches nothing.
- **The hardening tests hold on newer gits and for non-root users.**
  - Git 2.56 refuses a lazy fetch under `GIT_NO_LAZY_FETCH` without
    printing "lazy fetching disabled", and reports only the missing object.
    The fetch tests now prove why git failed either by a stated refusal or
    by stderr naming the dropped tree.
  - The lazy-fetch layer test skips only when the trap actually ran (a git
    without `GIT_NO_LAZY_FETCH`: before 2.44, unless backported), and says
    so when it does. Before, it also skipped silently on 2.56, so that
    layer went unchecked there. A new control shows the hardened git with
    both fetch layers off does fetch, so each layer's refusal is its own.
  - The commit-graph forgers make git's read-only file writable before
    writing it, so they work as a CI runner's user, not only as root.
- **Diffs are tree-to-tree only.** `diff_commits` resolves each side with
  `rev-parse --verify --quiet --end-of-options <rev>^{commit}`, takes the
  merge base itself, and diffs the two object ids. A working-tree diff
  would run `filter.<driver>.clean`. Diff options come from an allowlist;
  `run_git` runs only `rev-parse` and `merge-base`.
- **An unreadable `ci.yml` patch forces a full rebuild with every
  toolchain.** Unreadable means git failed, timed out (30 seconds; a FIFO
  `include.path` blocks forever), printed a file header with no hunk
  (binary attribute, mode-only edit), or printed nothing for a file it had
  listed. Before, each of these read as "no toolchain changed", and a
  blocked git hung the build tool. A blocked git costs one timeout, not one
  per step: the old two-attempt fallback (`base...HEAD`, then `base HEAD`)
  is gone, since `diff_commits` takes the merge base itself.
- `src/gitexec_tests.rs` plants each trap in a hostile repository, checks
  that an unhardened git falls for it, then checks that the build tool does
  not; each layer is also tested on its own. A lexer-based ratchet (test
  items skipped) rejects any other way of starting a program or loading
  foreign code (`Command`, `CommandExt`, `pre_exec`, `libc`, `nix`,
  `posix_spawn`, `execvp`, `asm`, `libloading`, `extern` blocks, a `"git"`
  literal, and `include!` or `#[path]`, which pull in code it would not
  read) in any file under `src/` other than `gitexec.rs` and `executor.rs`.
  A `#[cfg(test)]` on a field or parameter skips only that field, an
  escaped quote (`'\''`, `b'\''`) never closes a literal, and a test item
  whose end is never found is reported rather than skipped. `tests/hardened_git_cli.rs` runs
  the binary on scratch repositories and reads the plan it writes.

## Unreleased - raw change paths from git

- The revisions are closed with `--`, so files committed under the same names as the revisions can no longer make `git diff` refuse to answer.
- Change detection now reads `git diff --no-renames --name-only -z`, so paths arrive as raw, NUL-terminated bytes. Before, git C-quoted any path holding non-ASCII bytes, `"`, `\` or a control character; the quoted text matched no package prefix and the owning package was silently not selected (#20999).
- A rename now lists its old path as well as its new one, so the package a file left is rebuilt too.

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

## [0.2.11] - 2026-09-27

### Fixed

- Replace recursive byte-slice glob matching with compiled Unicode-scalar
  tokens and bounded rolling-row dynamic programs for both path segments and
  complete paths.
- Implement the portable character-class contract, including leading `!`
  negation, ascending ranges, literal edge hyphens and leading brackets, and
  stable typed rejection of descending or host-ambiguous class operators.
- Compile and validate every declared source glob before filesystem traversal,
  then reuse the compiled list so an invalid later pattern cannot be hidden by
  an earlier match or an exact BUILD-front shortcut.

## [0.2.10] - 2026-08-30

### Fixed

- Exclude the language-neutral source-collection contract's exact 26 generated,
  dependency, VCS, cache, and temporary directory components from extension
  and declared-source hashing before matching files. Preserve case variants
  and near names, and do not traverse POSIX directory links or Windows
  junction/reparse points.

## [0.2.9] - 2026-08-30

### Added

- Add a pure, host-free extra CI toolchain declaration evaluator. It consumes
  all 11 language-neutral fixtures and independently covers platform BUILD
  precedence, bounded UTF-8 inputs, exact declaration grammar, affected and
  forced scheduling, fresh canonical boolean maps, and stable unsupported
  diagnostics.

## [0.2.8] - 2026-08-30

### Fixed

- Exclude Dune's exact case-sensitive `_build` output component before package
  discovery checks for BUILD files, while preserving source directories named
  `_Build` or `_build-example`. Both the shared language-registry fixture and
  direct native regressions cover the boundary.

## [0.2.7] - 2026-08-25

### Added

- Add a process-free orphan-crate validator that consumes all four shared
  conformance fixtures, applies ancestor BUILD coverage and fixed empty-BUILD
  precedence, validates and redacts exemption-ledger failures, filters exact
  artifact components, detects NFC/full-casefold duplicate identities, and
  emits deterministically ordered diagnostics plus pending-exemption counts.
  Canonical detail ordering matches the neutral Python oracle's ASCII JSON
  escaping even when stale exemption paths contain non-ASCII scalars.

## [0.2.6] - 2026-08-25

### Added

- Require the shared tracked-artifact snapshot's explicit Unicode 17.0.0
  version and prove the pinned Rust tables against the Todhri NFC and outlined
  compatibility-letter version sentinels.

## [0.2.5] - 2026-08-24

### Added

- Add a process-free tracked-artifact validator that consumes all five shared
  conformance fixtures, validates portable paths with hostile-input redaction,
  detects Unicode compatibility aliases of `node_modules` with one pinned
  Unicode 17.0.0 normalization/casing snapshot, and preserves Unicode-scalar
  diagnostic ordering across regular, symlink, and reparse metadata.

### Fixed

- Skip Cabal `dist-newstyle` output during discovery so generated Haskell
  artifacts cannot become packages or fail the shared language-registry case.

## [0.2.4] - 2026-08-02

### Fixed

- Classify every canonical established, emerging, execution-target, domain,
  and build-language bucket during discovery while retaining the shared
  `dotnet` program host bucket, and exclude specification fixture trees from
  the buildable package universe.
- Reject duplicate qualified package identities with
  `DUPLICATE_PACKAGE_IDENTITY`, sorted repository-relative paths, CLI exit code
  2, and no checkout-path disclosure. Unit and real CLI coverage consume the
  language-neutral discovery fixtures.

## [0.2.3] - 2026-08-02

### Fixed

- Preserve a `programs` segment in discovered program identities and prefer
  library packages when an ecosystem dependency alias is shared. This keeps
  `code/packages/elixir/grammar_tools` distinct from its CLI program and
  resolves the program's dependency to the library.
- Reject genuine dependency self-edges with `DEPENDENCY_SELF_EDGE`, stable
  package, dependency, and repository-relative manifest identities, CLI exit
  code 2, and no checkout-path disclosure instead of panicking in the graph.
  Resolver and CLI coverage consume the language-neutral Elixir fixtures.

## [0.2.2] - 2026-08-02

### Fixed

- Decode Lua `.rockspec` metadata as strict UTF-8 before parsing dependencies.
  Invalid bytes now fail closed with `METADATA_INVALID_UTF8`, stable package and
  repository-relative manifest identity, CLI exit code 2, and no checkout-path
  disclosure. Resolver and CLI coverage consume the shared positive and
  invalid-byte conformance fixtures and require the exact expected edge set.

## [0.2.1] - 2026-07-12

### Fixed

- **Clippy/dead-code cleanup for Rust 1.97**: the `-clippy` pass runs
  `cargo clippy -- -D warnings` under the CI `stable` toolchain (now 1.97),
  which surfaced new lints. Addressed `needless_late_init` (`cache.rs`),
  `manual_is_multiple_of` and `question_mark` (`main.rs`), `collapsible_if`
  (`glob_match.rs`), `unwrap_or_default` (`graph.rs`), and `manual_split_once`
  (`resolver.rs`). Removed the never-read `BuildResult` fields `package_name`
  (the results map is already keyed by name) and `return_code`, gated the
  test-only `build_known_names` helper behind `#[cfg(test)]`, dropped an unused
  test import, and annotated the intentionally many-argument `execute_builds`
  orchestrator with `#[allow(clippy::too_many_arguments)]`.

## [0.2.0] - 2026-03-22

### Added

- **Glob matching module** (`glob_match.rs`): Pure string-matching glob utility supporting `**` (zero or more directory segments), `*`, `?`, and literal patterns.
- **Strict input filtering in git diff**: `map_files_to_packages()` now respects Starlark `declared_srcs` patterns. For Starlark packages, only files matching declared source patterns (or BUILD files) trigger rebuilds.
- **Build plan module** (`plan.rs`): Serializes/deserializes build plan as versioned JSON (`schema_version: 1`). Supports `write_plan()` and `read_plan()` with version checking.
- **`--emit-plan` CLI flag**: Writes build plan JSON to a file and exits.
- **`--plan-file` CLI flag**: Reads a previously emitted build plan, skipping discovery/resolution/diff.

## [0.1.0] - 2026-03-19

### Added

- **Complete Rust port** of the Go build tool with identical behavior and algorithms.
- **Package discovery** via recursive DIRS/BUILD file walking. Supports platform-specific BUILD files (BUILD_mac, BUILD_linux) with automatic fallback to generic BUILD.
- **Dependency resolution** for Python (pyproject.toml), Ruby (.gemspec), Go (go.mod), and Rust (Cargo.toml). Internal dependencies are mapped using ecosystem-specific naming conventions.
- **SHA256 content hashing** for incremental builds. Two-level hashing: individual files are hashed, then all hashes are concatenated and hashed again. Language-aware file filtering.
- **Dependency hashing** to propagate changes through the dependency tree. If a transitive dependency changes, all dependents are rebuilt.
- **JSON-based build cache** (.build-cache.json) with atomic writes via temporary file + rename.
- **Git-based change detection** as the default mode. Uses three-dot diff (`base...HEAD`) with fallback to two-dot diff.
- **Parallel execution** using Rayon's work-stealing thread pool. Packages are built in topological levels -- packages in the same level run in parallel.
- **Failure propagation** -- if a package fails, all transitive dependents are marked "dep-skipped".
- **Build report** with aligned columns showing package name, status, and duration. Summary line shows counts by status category.
- **CLI flags**: --root, --diff-base, --force, --dry-run, --jobs, --language, --cache-file (using clap with derive feature).
- **Language filtering** to build only Python, Ruby, Go, Rust, or all packages.
- **Embedded directed graph** implementation with topological sort, independent groups, and affected-node queries.
- Comprehensive unit tests across all eight modules.
- Knuth-style literate comments throughout the codebase explaining design decisions.
- Cross-platform BUILD command execution (sh -c on Unix, cmd /C on Windows).

### Dependencies

- clap 4 (CLI parsing with derive macros)
- rayon 1.10 (parallel execution)
- serde + serde_json 1 (JSON cache serialization)
- sha2 0.10 (SHA256 hashing)
- toml 0.8 (Cargo.toml and pyproject.toml parsing)
- num_cpus 1.16 (CPU count detection)
