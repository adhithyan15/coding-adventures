# Changelog

All notable changes to the Ruby build tool are documented in this file.

## [Unreleased] - grafts tests forge a DAG (#22524)

### Tests

- `test_grafts_cannot_hide_committed_changes` wrote one graft line, `base X`,
  where X's real parent is base. That made the two each other's ancestors, and
  git's date-ordered merge-base walk answered by which second each commit
  landed in. X now also gets base's own parent, so the history stays a DAG.
- The test asks git (`rev-list --parents`) whether the graft took. If it did
  not, the test fails unless `BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS=1`, which
  turns it into a skip.
- New `test_replace_refs_cannot_hide_committed_changes`: the same forgery
  with `git replace --graft`. Its negative control always runs.
- The fixtures and negative controls unset the variables that redirect git
  (`GIT_GRAFT_FILE`, `GIT_NO_REPLACE_OBJECTS`, `GIT_DIR`, `GIT_SHALLOW_FILE`
  and the rest). The build tool's own entry points run without them too.

## Unreleased - bounded reads after git exits (#22422)

- `capture` no longer waits without a bound for git's output once git has
  exited. A process git started, such as a hook or a helper, can inherit
  the pipes and hold them open after git exits. Before, `out_reader.value`
  then waited until that process closed them, which could block the build
  tool indefinitely.
- Both paths, the normal exit and the timeout kill, now go through
  `finish`. It waits at most `READ_GRACE_SECONDS` (1 s) per pipe, then
  closes the pipe and reports the read as unfinished.
- An unfinished read fails closed. The result has `ok: false`,
  `timed_out: true` and empty stdout, and its stderr says why. A cut-short
  diff would otherwise read as "nothing changed". Callers already treat
  `timed_out` as final and do not retry it.
- `finish` replaces `drain`, and also says whether the read reached the
  end.
- The security review of #22398 found this.
- Tests:
  - a fake git that leaves a child holding its pipes now fails closed in
    about a second; with the old reads it waited the child's full 20 s,
    which is the negative control;
  - a control fake git that closes its pipes still succeeds with all of
    its output.
  The held-pipe test records its child's pid and kills it afterwards, so
  no stray process outlives the test.

## Unreleased - which git, and with what environment (#22382)

- `capture`'s reader threads are made by `quiet_reader`, which sets
  `report_on_exception = false`. When `drain` closes a pipe that someone
  else holds open, the read ends in `IOError`. `drain` already handles that
  at join, but Ruby also printed "terminated with exception" on standard
  error. macOS CI showed it.
- `test_walks_outside` checks both spellings of the root, as `resolve_git`
  does. On macOS the temp dir is under a symlink (`/var` → `/private/var`).
  The walk resolves it, so a lambda that knew only the unresolved spelling
  never saw the repository, and the walk raised `ENOENT` further on. The
  code was right; the test was not.
- The inside checks also look at the found file's directory, with its
  symlinks resolved, both by spelling and by identity. A `PATH` entry can
  reach the checkout through an alias outside it (`/x/link` pointing at the
  repository). Before, a git there that was itself a symlink back out
  passed every check, because neither the found spelling nor the resolved
  file was inside. The Perl port's security review found this (#22401).
- `walks_outside?` also walks the found path the way the kernel resolves
  it, one name and one symlink hop at a time. Every directory a name is
  read from must be outside the root by spelling and by identity. Two cases
  passed before, though in both the repository chose the program:
  - a chain that passes through the repository part-way and ends outside
    it (`/opt/bin/git` → `repo/tools/git` → `/tmp/x`);
  - a `PATH` directory under an alias that the repository turns into a
    symlink out (`/x/link/out`, with `repo/out` → `/tmp`).

  A loop, a failed `lstat` or `readlink`, or a drive-relative target
  refuses. Drive prefixes are parsed only on Windows.
- `GitExec` now finds git itself, and only in absolute `PATH` entries. Before,
  it started a bare `"git"`. A relative `PATH` entry, or Windows' implicit
  current directory, would find a git checked into the repository. On
  Windows only `git.exe` is accepted.
- The git that runs is the resolved file (`File.realpath`). It runs through
  the `[program, argv0]` form, so there is no shell and no second `PATH`
  search. On Windows the resolved file must also be an `.exe`.
- A git that is, or lies under, the repository root is refused. Any one of
  three checks refuses:
  - the spelling, case ignored, on whole path components;
  - the resolved path;
  - file identity, by `File.identical?` after a `File.stat` that must
    succeed, because `File.identical?` answers false on an error.

  A step that cannot answer also refuses. With no trustworthy git, every
  command returns a failed `Result`, as if git were not installed, and
  every caller already builds more.
- The environment is built from nothing and passed with `unsetenv_others`.
  Before, it was merged over the inherited one. It holds:
  - the old hardening;
  - `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null` and
    `GIT_PAGER=cat`;
  - `GIT_CEILING_DIRECTORIES` set to the resolved root's parent. A parent
    holding `:` or `;` is refused, because git splits the list there.
  - `SYSTEMROOT`, on Windows only.

  A caller's `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
  `GIT_CONFIG_PARAMETERS` or `GIT_EXEC_PATH` no longer reaches git. The
  operator's global `safe.directory` is not read either, as in the Go build
  tool (#22197).
- `git_env` now takes the repository root and returns the whole environment,
  or `nil`.
- New tests:
  - each redirect variable is shown to move plain git's answer, and not
    the build tool's;
  - the ceiling stops at the root, also under an `a:b` parent;
  - a planted git is refused whether reached through `PATH`, a symlink or a
    symlinked root, and an end-to-end change list falls back without
    running it;
  - each inside check refuses on its own;
  - the identity walk raises rather than answering false;
  - the program, argv0, environment and `unsetenv_others` are exactly as
    built.
- Negative controls, each caught by at least one test:
  - inheriting the environment;
  - dropping the ceiling;
  - running a bare `git`;
  - disabling the inside checks;
  - accepting relative entries;
  - dropping the separator check;
  - dropping the `.exe` check;
  - skipping either `File.stat`.
- Tests stub with a small local helper, because Minitest 6 dropped
  `minitest/mock`.

## Unreleased - hardened git invocations (#21847)

Ports the reviewed Go and Python design. Every git command the build tool
runs now goes through one helper, `BuildTool::GitExec`.

- **Nothing in the repository can make git start a program.** Every call
  passes `--no-pager --work-tree=.` and turns off `core.fsmonitor`,
  `core.hooksPath`, `core.alternateRefsCommand`, `credential.helper`,
  `core.askPass` and `core.commitGraph` (and silences
  `advice.graftFileDeprecated`). Diffs add `--no-ext-diff --no-textconv
  --submodule=short --ignore-submodules=none --no-color --text
  --no-relative --inter-hunk-context=0`. The environment sets
  `GIT_NO_LAZY_FETCH=1`, an empty `GIT_ALLOW_PROTOCOL`,
  `GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`, `GIT_NO_REPLACE_OBJECTS=1`,
  `GIT_GRAFT_FILE=/dev/null` and `GIT_TEST_COMMIT_GRAPH=0`, and stdin is
  closed. A missing object is
  never fetched, over any transport: repository config would choose where
  the fetch goes and which `http.*` settings it uses.
- **Repository config cannot reshape what the diff says.**
  `--inter-hunk-context=0` stops `diff.interHunkContext` from fusing a
  toolchain-line hunk with a nearby shared `run:` edit, which would make
  the shared edit read as context of a toolchain-only hunk.
  `GIT_GRAFT_FILE=/dev/null` stops `.git/info/grafts` from moving the merge
  base past committed changes, which would drop them from the change list.
  `core.commitGraph=false` stops a planted `.git/objects/info/commit-graph`
  from swapping the tree git uses for a commit (git believes the graph
  without checking its checksum), which made the diff between two commit
  ids list nothing; `GIT_TEST_COMMIT_GRAPH=0` stops an inherited value from
  turning the graph back on. These cover repository config and info files;
  someone who can rewrite `.git` outright can still make a diff say less,
  though git still starts no program and fetches nothing.
  Each has a real-git test with a negative control showing an unhardened
  git is fooled.
- **The hardening tests hold on newer gits and for non-root users.** Git
  2.56 refuses a lazy fetch under `GIT_NO_LAZY_FETCH` without printing
  "lazy fetching disabled" and reports only the missing object, so the
  fetch tests prove why git failed by a stated refusal or by stderr naming
  the dropped tree. The lazy-fetch layer test skips only when the trap
  actually ran (a git without `GIT_NO_LAZY_FETCH`: before 2.44, unless backported); before, it also skipped silently on
  2.56. The commit-graph forger makes git's read-only file writable before
  writing it, so it works as a CI runner's user, not only as root.
- **Diffs are tree-to-tree only.** `GitExec.diff_commits` resolves each side
  with `rev-parse --verify --quiet --end-of-options <rev>^{commit}`, takes
  the merge base itself, and diffs the two object ids. A working-tree diff
  would run `filter.<driver>.clean`. Diff options come from an allowlist;
  `GitExec.run_git` runs only `rev-parse` and `merge-base`.
- **An unreadable `ci.yml` patch forces a full rebuild with every
  toolchain.** Unreadable means git failed, timed out (30 seconds; a FIFO
  `include.path` blocks forever), printed a file header with no hunk (binary
  attribute, mode-only edit), or printed nothing for a file it had listed.
  Before, each of these read as "no toolchain changed".
- **A full rebuild requested by `ci.yml` now plans every package.** Before,
  `build.rb` went on to map the other changed files to packages and, when
  `ci.yml` changed alone, planned nothing.
- `test/test_git_exec.rb` plants each trap in a hostile repository, checks
  that an unhardened git falls for it (the negative control), then checks
  that the build tool does not. Each layer is also tested on its own. A
  Ripper ratchet rejects any other way of starting a program outside
  `git_exec.rb` and `executor.rb`.

## Unreleased - raw change paths from git

- The revisions are closed with `--`, so files committed under the same names as the revisions can no longer make `git diff` refuse to answer.
- Change detection now reads `git diff --no-renames --name-only -z`, so paths arrive as raw, NUL-terminated bytes. Before, git C-quoted any path holding non-ASCII bytes, `"`, `\` or a control character; the quoted text matched no package prefix and the owning package was silently not selected (#20999).
- A rename now lists its old path as well as its new one, so the package a file left is rebuilt too.
- Output is read in binary mode, independent of the locale encoding.

## Unreleased - BUILD-001 registry update

- Source-input registry and repository boundary updated for BUILD-001 (generated wasm artifacts are built, not committed): `code/packages/rust/engram-wasm/pkg/engram_engine.wasm` is no longer an exact package input of `rust-engram-wasm-build-inputs`, and `visicalc-html/vendor/spreadsheet-engine-wasm.js` is no longer a cross-package input of the Deno VisiCalc boundary. Registry digest is now `8f3d9ee3...`, boundary digest `ec516870... (combined with the #19050 TypeScript boundary sync)`.

## [Unreleased]

### Changed

- Dependency hashing now uses hashing-v1 frames over sorted canonical package
  identities and decoded raw SHA-256 digests, with bounded identity counts,
  stable fail-closed digest validation, and raw package/dependency combination.
  Native tests dynamically consume the closed neutral adversarial dependency
  roster, and both CLI paths compute every package digest before dependency
  hashing so discovery order cannot create a missing-digest cache identity.
- A process-free Ruby graph and diff-selection core now consumes the exact
  eight-graph and twelve-diff neutral fixture roster. It validates complete
  topology before returning canonical levels, closes changed packages through
  dependents and prerequisites, verifies repository-boundary SHA-256 evidence,
  handles shared-input fanout and exact BUILD fronts, and enforces the
  50,000,000 Unicode-scalar match-work ceiling before matching. Legacy CLI
  discovery and Git execution remain separate from this pure contract.
- Source collection now loads a byte-for-byte packaged snapshot of the
  checked 23-language, seven-role registry instead of a ten-language global
  suffix/name allowlist. Extension mode includes exact scoped companions and
  package-bound Engram WASM or site inputs without widening ordinary packages;
  declared mode retains only universal, root metadata, and fixed-path inputs
  outside its explicit globs. The full snapshot and digest are pinned, and all
  seven package-local neutral cases run through the native collector. A sync
  command and BUILD check keep installed package data current.
- Source hashing now follows the 27-component neutral generated-directory
  registry, pruning exact lowercase `blib` while retaining `Blib` and
  `blib-example` in both extension and declared-source modes.
- Declared source globs now use a bounded Unicode-scalar matcher with the
  portable build-tool v1 character-class grammar instead of `File.fnmatch`
  and recursive suffix slicing. Hasher and Git-diff callers compile and
  validate every pattern before enumerating candidates, reuse the compiled
  form, raise one stable typed error for ambiguous or descending classes, and
  preserve Python-compatible leading-dot behavior.
- Source hashing now recognizes OCaml `.ml` and `.mli` inputs, root-only
  `.opam`, `.ocamlformat`, and `dune-project` metadata, recursive extension-
  mode `dune`, and exact supported BUILD fronts. Declared mode retains root
  metadata independently of globs while nested manifests require an explicit
  match. Package hashes use the
  language-neutral hashing-v1 stream of sorted repository-relative UTF-8 paths
  and exact raw bodies framed by unsigned 64-bit big-endian lengths, so
  same-content renames invalidate the cache without leaking checkout paths or
  host metadata.
- Source hashing now prunes the complete exact, case-sensitive 26-component
  generated-directory registry before extension or declared-source matching.
  Both neutral source-collection fixtures cover the native Ruby projection,
  including retained case variants and near names, `specs` eligibility, and
  the existing directory-link boundary.
- Extra CI toolchain declarations now use a pure bounded Ruby snapshot
  evaluator that independently consumes all 11 language-neutral fixtures. It
  applies exact platform BUILD precedence, UTF-8 byte and logical-line limits,
  affected-only and forced scheduling, deeply frozen canonical metadata, fresh
  result maps, and stable unsupported diagnostics without host authority.
- Discovery now excludes Dune's exact, case-sensitive `_build` directory
  component while preserving `_Build` and `_build-example`, restoring the
  shared language-registry fixture after its OCaml generated-output decoy was
  added.
- Orphan-crate snapshots now use the shared build-tool v1 process-free
  contract. The pure Hash-in/result-out validator consumes all four
  language-neutral fixtures, derives direct and component-wise ancestor BUILD
  coverage, rejects empty BUILDs and malformed or stale exemption entries,
  reports active PENDING debt, redacts hostile paths, and uses the pinned
  Unicode 17 substrate for portable identity and deterministic ordering.
- Tracked-artifact snapshots now use the shared build-tool v1 portable-path
  policy with deterministic, root-redacted diagnostics. The pure in-memory
  validator consumes all five language-neutral fixtures and uses generated,
  source-embedded Unicode 17 tables for NFC, NFKC, full default case folding,
  and uppercase behavior; the Unicode License v3 notice ships with the source.
- Discovery now excludes Cabal's exact, case-sensitive `dist-newstyle`
  directory component while preserving case variants and near-name source
  directories, matching the shared language-registry fixture.
- Discovery now consumes the canonical language registry, excludes
  specification fixture trees, preserves `programs` package identities, and
  fails closed on duplicate qualified identities with root-redacted paths and
  CLI exit code `2`.
- Resolution now preserves package/program identities and consumes qualified
  dependencies from selected legacy BUILD `# build-tool: deps=` comments. The
  shared identity and dependency fixtures cover canonical and legacy paths.
- Canonical multiline Starlark `BUILD` files now parse and evaluate without a
  raw-command fallback. The evaluator injects the normalized v1 context,
  supports nested loaded rule functions and keyword arguments, and extracts
  validated structured commands deterministically.
- Once a `BUILD` file is classified as Starlark, parse, load, evaluation,
  target-selection, and structured-command errors fail closed instead of being
  downgraded to warnings and reinterpreted as shell lines.
- Starlark evaluation failures redact the checkout root from CLI diagnostics.
- The build-tool Gemfile now imports the repository-owned Starlark
  interpreter's authoritative dependency closure. Clean `bundle exec` source-
  tree runs load the evaluator without manual `RUBYLIB`, and tests no longer
  skip when that runtime is unavailable.
- Lua rockspecs are decoded from raw bytes as strict UTF-8 before dependency
  parsing. Malformed metadata raises a typed `METADATA_INVALID_UTF8` error with
  stable package and repository-relative manifest identity.
- The real CLI maps only that metadata error to exit code 2 and root-redacted
  stderr. Shared valid and invalid fixtures, literal U+FFFD, and five malformed
  UTF-8 classes are covered by the Ruby test suite.

### Fixed

- `DEPENDENCY_SELF_EDGE` diagnostics cut the manifest path at the **last**
  `code/packages/` or `code/programs/` pair (security review, round 2). The
  first match printed the checkout's own directory when the repository sits
  under a directory that itself holds such a pair; the self-edge tests now
  place the checkout under `code/packages/checkout/` to pin it.
- Cargo link-table security fixes. Inline values continuing onto later lines
  are joined in linear time: a `TomlBracketScanner` carries the bracket
  depth, the open string's delimiter and a pending escape from line to line
  (so a string left open at a line end still continues after the joining
  space), and the pieces are joined once, instead of rescanning the growing
  value for every appended line, which was quadratic. Quoted field and
  sub-table keys (`a = { "path" = "../a" }`, `'package' = "..."`) are read as
  the bare key, compared verbatim and case-sensitively, per the amended
  contract. A Cargo path entry that resolves to the crate itself is now
  `DependencySelfEdgeError` (`DEPENDENCY_SELF_EDGE`, repository-relative
  manifest; `build.rb` exits 2) instead of a silently drawn self-loop.
  `trim_spaces_and_tabs` is an index scan (its `/[ \t]+\z/` was quadratic in
  a long interior run of spaces) and the `[package]` `name` reader uses
  `[ \t]*` instead of `\s*` (quadratic in a run of blank lines). Tests: the
  11 new one-shape cases (57, now with a row-count assert), a 20,000-line
  continuation, a 100 KB run of spaces, 100,000 blank lines before the name,
  self-edges by alias, by name and from a target table, and a CLI exit-2
  test.
- Rust resolution now reads path dependencies from `[build-dependencies]`,
  `[build_dependencies]` and every `[target.<cfg>.…]` form of the three link
  tables, not just the top-level `[dependencies]`, and reads the
  `[dependencies.<name>]` sub-table form, so a change to a crate used only by
  a build script or on one target now rebuilds its dependents. This implements
  the Rust line procedure of `code/specs/build-tool-conformance.md`, ported
  from the Go reference: headers are split into dotted-key segments outside
  strings (quoted cfgs stay one segment, table names compare case-sensitively,
  `[[...]]` and malformed headers end the table); comments are stripped
  outside strings; inline values whose arrays continue onto later lines are
  joined; `path` and `package` field keys must be exact and hold one non-empty
  string; names are ASCII-lowercased and deduplicated. Dev-dependencies (every
  form), `[patch]`, `[replace]`, `[workspace]` and registry entries add no
  edge.
- The old reader counted any `[dependencies]` line mentioning `path`, so a
  registry entry with `features = ["path"]` drew an edge, and it looked up
  the entry key instead of a `package` rename. Both are fixed. Manifests are
  now scanned as raw bytes, independent of the default external encoding.
- Tests: the 46 one-shape cases of the Go reference
  `TestCargoLinkDependencyNames`, duplicate collapse, byte-level BOM/CRLF
  reading, and the shared `resolution-rust-field-aware.json` fixture. The
  reader returns the same dependency names as the Go reader for all 1,650
  tracked `Cargo.toml` files.

## [0.3.0] - 2026-03-29

### Added

- **TypeScript dependency resolution**: `parse_typescript_deps()` in `resolver.rb` parses `package.json` for `@coding-adventures/` scoped dependencies. `build_known_names()` maps TypeScript packages to npm scoped names.
- **Rust dependency resolution**: `parse_rust_deps()` parses `Cargo.toml` `[dependencies]` sections with `path =` references. `build_known_names()` maps Rust packages to their crate names.
- **Swift dependency resolution**: `parse_swift_deps()` parses `Package.swift` `.package(path: "../dep-name")` references. `build_known_names()` maps Swift packages to their directory names.
- **Library-over-program priority** in `build_known_names()`: library packages take priority over programs for the same ecosystem dependency name, preventing self-loop resolution.
- **Elixir enhancement**: `build_known_names()` now reads the actual `app:` atom from `mix.exs` for accurate resolution, in addition to the convention-based name.
- **Missing language extensions in `hasher.rb`**: `SOURCE_EXTENSIONS` and `SPECIAL_FILENAMES` now cover TypeScript (`.ts`, `.tsx`, `.json`; `package.json`, `tsconfig.json`, `vitest.config.ts`), Rust (`.rs`, `.toml`; `Cargo.toml`, `Cargo.lock`), Elixir (`.ex`, `.exs`; `mix.exs`, `mix.lock`), and Starlark (`.star`).
- **`build_content`, `is_starlark`, `declared_srcs`, `declared_deps` fields** on `Package` struct in `discovery.rb` for Starlark BUILD file support.
- **`build_content` populated in `walk_dirs`**: raw BUILD file text is now read during discovery for Starlark detection.
- **`affected_set` parameter** on `Executor.execute_builds()`: packages not in the affected set are now skipped (status `"skipped"`) in git-diff mode.
- **Git diff step** in `build.rb` CLI: step 5 now runs `GitDiff.get_changed_files` and `map_files_to_packages`, computes transitive dependents, and expands prerequisites. Packages outside the affected set are efficiently skipped.
- **`--diff-base` flag**: specifies the git ref to diff against (default: `origin/main`).
- **`--detect-languages` flag**: outputs `needs_<lang>=true|false` for all languages to stdout and `$GITHUB_OUTPUT`. Go is always included.
- **Expanded `--language` choices**: now accepts `typescript`, `rust`, `elixir`, `lua`, `perl`, `swift` in addition to `python`, `ruby`, `go`.
- **`--emit-plan` implementation**: previously parsed but not implemented; now fully serializes the build plan (packages, edges, affected list, languages needed) to JSON and exits.
- **`--plan-file` implementation**: previously parsed but not implemented; now reads a pre-computed plan, reconstructs packages and graph, re-reads platform-specific BUILD files for non-Starlark packages, and runs the build.
- **Starlark evaluation step** in `build.rb`: after discovery, Starlark BUILD files are evaluated via `starlark_evaluator.rb` to extract declared targets, sources, and commands.
- **`ALL_LANGUAGES` constant**: canonical ordered list of all supported languages.
- **`SHARED_PREFIXES` constant**: narrows shared-file detection to `.github/workflows/ci.yml` only.
- **`expand_affected_set_with_prereqs()`**: ensures transitive prerequisites of affected packages are scheduled on fresh CI runners.
- **`emit_build_plan()`, `run_from_plan()`, `detect_needed_languages()`, `compute_languages_needed()`, `output_language_flags()`, `rebuild_argv()` helpers** extracted for clarity.

## [0.2.0] - 2026-03-22

### Added

- **Glob matching module** (`glob_match.rb`): Pure string-matching glob utility supporting `**` (zero or more directory segments), `*`, `?`, and literal patterns. No filesystem access needed.
- **Strict input filtering in git diff**: `map_files_to_packages` now respects Starlark `declared_srcs` patterns. For Starlark packages, only files matching declared source patterns (or BUILD files) trigger rebuilds.
- **Build plan module** (`plan.rb`): Serializes/deserializes build plan as versioned JSON (`schema_version: 1`). Supports `write_plan` and `read_plan` with version checking.
- **`--emit-plan` CLI flag**: Writes build plan JSON to a file and exits.
- **`--plan-file` CLI flag**: Reads a previously emitted build plan, skipping discovery/resolution/diff.

## [0.1.0] - 2026-03-18

### Added

- Initial Ruby port of the Python build tool.
- `discovery.rb` -- Package discovery via DIRS/BUILD files with platform-specific BUILD file support (BUILD_mac, BUILD_linux).
- `resolver.rb` -- Dependency resolution from pyproject.toml, .gemspec, and go.mod with a self-contained DirectedGraph implementation (Kahn's topological sort).
- `hasher.rb` -- SHA256 file hashing for change detection with two-level hashing (per-file then combined) and dependency hash computation.
- `cache.rb` -- JSON-based build cache with atomic writes (write-to-tmp-then-rename) for safe incremental builds.
- `executor.rb` -- Parallel build execution via `Thread.new` + `Open3.capture3`, respecting topological build order with dep-skip propagation on failure.
- `reporter.rb` -- Human-readable build report table with status counts.
- `build.rb` -- CLI entry point with OptionParser flags: --root, --force, --dry-run, --jobs, --language, --cache-file.
- Minitest test suite with SimpleCov coverage for all 6 modules.
- Test fixtures: simple (single package) and diamond (4 packages with diamond dependency shape).
