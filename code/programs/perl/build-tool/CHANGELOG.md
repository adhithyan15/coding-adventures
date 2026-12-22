# Changelog

All notable changes to the Perl build tool are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

---

## Unreleased - which git, and with what environment (#22382)

- **Git found by the tool itself.** `GitExec` looks git up only in absolute
  `PATH` entries, on both capture paths. Before, the pipe path exec'd a bare
  `git`, which searched `PATH` at exec time. A relative entry, or a
  `PATH` that a build step had edited, could reach a git checked into the
  repository. On Windows only `git.exe` is looked for, and the file it
  resolves to must be an `.exe`.
- **The resolved file is what runs.** The program run is the file found with
  every symlink resolved (`Cwd::abs_path`), exec'd by absolute path: no
  shell, and no second search. It is returned in the platform's own spelling
  (`File::Spec->canonpath`), so on Windows `C:\...` rather than the `C:/...`
  that `abs_path` writes, as the other ports return it. The first absolute entry holding a git
  decides. If that git is inside the repository it is refused, not skipped,
  so a planted git cannot steer the search to a later entry.
- **Three inside checks, and any one refuses** a git that is, or lies under,
  the repository root. Each looks at the file as found, the file resolved,
  and the found file's directory resolved, so a `PATH` alias outside the
  checkout that leads into it is caught. The root is compared both as given
  (made absolute, so the default `.` compares) and resolved. The checks
  are:
  - the spelling as found;
  - the resolved spelling, with slashes unified, case ignored and whole
    components compared;
  - `stat` identity at every directory above the program.

  A failed `stat` refuses. Where `stat` reports no inode numbers, the
  identity check abstains.
- **Refusal is a failed result.** With no trustworthy git every call returns
  a failed result, as if git were missing, and callers build more.
- **No current-directory check.** The old file-capture path also skipped
  `PATH` entries under the current directory. That check is gone: the
  search never depends on the current directory, and when run from `/` it
  refused every entry.
- **Environment built from nothing.** Both paths replace the whole
  environment. Before, the hardening was merged over the inherited
  environment. The new environment is:
  - the old hardening;
  - `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null` and
    `GIT_PAGER=cat`;
  - `GIT_CEILING_DIRECTORIES` set to the resolved root's parent. A parent
    holding `:` or `;` is refused, because git splits the list there.
  - `SYSTEMROOT`, on Windows.
- **`_walks_outside` resolves the found path as the kernel does,** one name
  and one symlink hop at a time. Every directory a name is read from must
  be outside the root by spelling and by identity. Two cases passed every
  other check, although in both the repository chose the program:
  - a chain that passes through the repository part-way and ends outside
    (`/opt/bin/git` → `repo/tools/git` → `/tmp/x`);
  - a `PATH` directory under an alias that the repository turns into a
    symlink out (`/x/link/out`, with `repo/out` → `/tmp`).

  A loop, a failed `lstat` or `readlink`, or a drive-relative target
  refuses. Drive prefixes are parsed only on Windows.
- **`GIT_ALLOW_PROTOCOL` is now `none`, not empty.** Git allows only the
  names listed, and `none` names no transport. On Windows, Perl passes a
  child no variable at all for an empty value, so the repository's
  `protocol.*.allow` settings applied again there.

  A caller's `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
  `GIT_CONFIG_PARAMETERS` or `GIT_EXEC_PATH` no longer reaches git. The
  operator's global `safe.directory` is no longer read either, as in the Go
  tool (#22197).
- **API change.** `git_env($root)` now takes the repository root. It returns
  the whole environment, or the empty list when the root has no ceiling.
  `resolve_git($root, @search)` replaces `_git_program`.
- **New tests:**
  - each redirect variable moves plain git's answer and not the build
    tool's;
  - the ceiling stops at the root, and a root under an `a:b` parent gets
    no git;
  - a planted git is refused whether reached through `PATH`, a symlink, a
    symlinked search entry or a symlinked root, and an end-to-end change
    list falls back without running it;
  - each of the three inside checks refuses where the other two do not;
  - an identity step that cannot stat dies rather than answering "outside";
  - a stand-in git that prints its environment sees exactly the built
    environment, on both paths.
- **Negative controls,** each caught by at least one test:
  - inheriting the environment, on either path;
  - dropping the ceiling;
  - exec'ing a bare `git`;
  - dropping either spelling check, or the identity check;
  - letting the identity check fail open;
  - accepting relative entries;
  - skipping a planted git instead of refusing it;
  - dropping the separator or `.exe` check;
  - ignoring a failed `stat`.

## Unreleased - gitexec tests on macOS

### Fixed

- Tests only. "git gets no descriptor the build tool inherited" accepts
  either outcome that proves the descriptor was closed: on Linux git skips an
  include of `/dev/fd/N` that is ENOENT and answers; on macOS fdescfs answers
  EBADF, which git treats as fatal ("Bad file descriptor"). It still fails if
  git read the inherited line ("bad config") or blocked on it.

## Unreleased - git runs on native Windows

### Fixed

- `GitExec.pm` now captures git's output through temporary files and a
  polled `waitpid(WNOHANG)` on native Windows, where `select()` cannot watch
  a pipe. Before, every call there spun to its deadline and reported
  `timed_out`, so each diff fell back to a full rebuild. The
  `capture => 'files' | 'pipes'` option of `run_git` and `diff_commits`
  selects the path (default: 'files' on Windows only), so Linux tests
  exercise it too. It is an option, not a package variable, so tests choose
  it without reaching into the module (CI-S16 R4).
- `t/18-gitexec.t` gains a subtest running the file-capture path.

### Security

- The file-capture path resolves git itself: absolute PATH entries only,
  never one inside the checkout or the current directory, because Windows
  would otherwise search the current directory first and could run a
  planted `git.exe`.
- A failed seek, read or close of git's output is now a failure, not an
  empty answer with `ok=1` (which would have built less).
- The reap after a timeout kill is bounded too, so a kill that fails cannot
  hold the build tool past its deadline.

## Unreleased - hardened git (#21847)

### Security

- Every git command now goes through the new `GitExec.pm`. The repository's
  own `.git/config` and info files can no longer make the build tool's git:
  - **run a program:** external diff, textconv, fsmonitor, hooks, or a clean
    filter (diffs compare two commit ids, never the working tree);
  - **fetch:** a lazy fetch from a partial clone, or any transport. This
    covers https, where `http.*` keys could overwrite a file through a cookie
    jar;
  - **answer with less:** through color, a binary attribute,
    `core.worktree`, `diff.relative`, `.git/info/grafts`, a forged
    commit-graph, `diff.interHunkContext` or a submodule's own config.
- The arguments and environment match the Go, Python, Ruby, TypeScript and
  Rust build tools. Revisions are resolved to commit ids first
  (`rev-parse --verify --end-of-options <rev>^{commit}`), so a revision
  spelled like an option is refused. Git reads the null device as standard
  input and starts without a shell, and every call has a 30-second deadline.
  A blocked git costs one deadline, not one per step.
- On Unix, git starts in a session of its own, with no controlling
  terminal, and every inherited descriptor above 2 is closed. So a config
  include of `/dev/tty` or `/dev/fd/N` cannot read the build tool's input.
  Python's `close_fds=True` does the same.

### Fixed

- **A shared `ci.yml` edit was read as no change.** The ci.yml patch was read
  through a shell command whose `-C` argument held a literal `\Q...\E`, so
  git always failed. The empty answer then read as "no toolchain changed":
  a shared edit (`runs-on:`, say) rebuilt nothing. The shell command also
  interpolated `--diff-base` unquoted.
- **An unreadable `ci.yml` patch now means a full rebuild with every
  toolchain.** This covers no answer, an empty patch for a listed file, a
  timeout, or a header with no hunk (binary, mode-only).
- **A changed `ci.yml` line that looks like a file header is now
  classified.** Inside a hunk, a removed `-- x` reads `--- x` and an added
  `++ x` reads `+++ x`. These were skipped as headers, so the edit went
  unread. Only lines between `diff --git` and the first `@@` are skipped
  now.
- **No change list now means a full rebuild.** Before, a git failure (an
  unknown `--diff-base`, a missing object) printed "No packages changed"
  and built nothing. The new `GitDiff::change_list` returns undef for "no
  answer" and `[]` for "nothing changed"; `changed_files` keeps its list
  form.

### Added

- `t/18-gitexec.t` adds 33 tests. Each trap is planted in a real repository
  and first fools a plain git (the negative control). Layer tests show each
  setting holds on its own, and a ratchet allows only `GitExec.pm` and
  `Executor.pm` to start programs.

## Unreleased - raw change paths from git

- The revisions are closed with `--`, so files committed under the same names as the revisions can no longer make `git diff` refuse to answer.
- Change detection now reads `git diff --no-renames --name-only -z`, so paths arrive as raw, NUL-terminated bytes. Before, git C-quoted any path holding non-ASCII bytes, `"`, `\` or a control character; the quoted text matched no package prefix and the owning package was silently not selected (#20999).
- A rename now lists its old path as well as its new one, so the package a file left is rebuilt too.
- Git is now started without a shell.

## Unreleased - BUILD-001 registry update

- Source-input registry and repository boundary updated for BUILD-001 (generated wasm artifacts are built, not committed): `code/packages/rust/engram-wasm/pkg/engram_engine.wasm` is no longer an exact package input of `rust-engram-wasm-build-inputs`, and `visicalc-html/vendor/spreadsheet-engine-wasm.js` is no longer a cross-package input of the Deno VisiCalc boundary. Registry digest is now `8f3d9ee3...`, boundary digest `ec516870... (combined with the #19050 TypeScript boundary sync)`.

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

## [0.1.0] — 2026-03-23

### Added

**Initial implementation of the Perl build tool** — fourth educational port
of the monorepo build system (after Go, Python, and Ruby).

#### Modules

- `CodingAdventures::BuildTool` — Main orchestrator. Wires Discovery → Resolver →
  GitDiff → Executor → Reporter into a complete build pipeline. Supports
  `--force`, `--dry-run`, `--jobs`, `--language`, `--diff-base`, `--verbose`.

- `CodingAdventures::BuildTool::Discovery` — Recursive BUILD file walk using
  `File::Find` (core module). Infers language from path components. Supports
  platform-specific BUILD files (BUILD_mac, BUILD_linux, BUILD_windows,
  BUILD_mac_and_linux). Skips .git, node_modules, __pycache__, vendor, target,
  and other non-source directories.

- `CodingAdventures::BuildTool::Resolver` — Dependency resolution for all 9
  languages: Perl (cpanfile), Python (pyproject.toml), Ruby (Gemfile), Go
  (go.mod), TypeScript (package.json), Rust (Cargo.toml), Elixir (mix.exs),
  Lua (.rockspec). Uses Perl's `/g` scan loop for concise regex matching.
  Includes an inline `CodingAdventures::BuildTool::Graph` implementation
  (to be replaced by `coding-adventures-directed-graph` once that package
  is published).

- `CodingAdventures::BuildTool::Hasher` — SHA256 content fingerprinting using
  `Digest::SHA` (core). Walks package directories, hashes source files sorted
  by relative path for determinism. Allowlists cover all 9 supported languages.

- `CodingAdventures::BuildTool::Executor` — Parallel build execution via
  `fork()`. Forks up to `--jobs` child processes per independent dependency
  group. Uses pipes for child-to-parent result communication. Falls back to
  sequential execution on Windows (where fork() is unavailable). Propagates
  failure: packages whose dependencies fail are marked "skip".

- `CodingAdventures::BuildTool::Cache` — JSON cache using `JSON::PP` (core).
  Stores SHA256 hashes per package after a successful build. On subsequent
  runs, compares current hashes against cached values to identify changed
  packages. Handles missing and corrupt cache files gracefully.

- `CodingAdventures::BuildTool::GitDiff` — Primary change detection mode.
  Runs `git diff --name-only <base>...HEAD` to find changed files. Maps files
  to packages by path prefix. Uses `graph->affected_nodes()` for transitive
  dependency propagation. Falls back from three-dot to two-dot diff if the
  merge base is unavailable.

- `CodingAdventures::BuildTool::Reporter` — Formatted terminal output.
  Prints `[PASS]`/`[FAIL]`/`[SKIP]` status lines with duration. Prints a
  summary table. Supports ANSI colour output (auto-detected from isatty).

- `CodingAdventures::BuildTool::Plan` — Build plan serialisation to JSON.
  Groups packages by dependency level. Used by `--dry-run` mode.

- `CodingAdventures::BuildTool::GlobMatch` — Converts glob patterns to Perl
  `qr//` regexes. Supports `*`, `**`, `?`, and `[...]` character classes.
  Used for filtering Starlark `srcs = glob([...])` patterns.

- `CodingAdventures::BuildTool::StarlarkEval` — Starlark BUILD file detection
  and rule-to-command mapping. Detects `load()` calls and known rule names.
  Maps `perl_library`, `py_library`, `go_library`, `ruby_library`,
  `ts_library`, `rust_library`, `elixir_library`, `lua_library` to their
  respective shell commands.

#### Entry Point

- `bin/build-tool` — CLI entry point. Uses `Getopt::Long` for argument parsing.
  Validates `--root` and `--jobs`. Delegates to `CodingAdventures::BuildTool->run()`.

#### Test Suite

88 test cases across 11 test files:

| File | Cases | What is tested |
|------|-------|---------------|
| `t/00-discovery.t` | 15 | Package discovery, language inference, platform BUILD |
| `t/01-resolver.t` | 20 | All language parsers, known names, graph structure |
| `t/02-hasher.t` | 10 | SHA256 hashing, extension allowlists |
| `t/03-executor.t` | 10 | Parallel execution, dep-skip, dry-run |
| `t/04-cache.t` | 8 | JSON cache roundtrip, change detection |
| `t/05-gitdiff.t` | 10 | Change detection, transitive propagation |
| `t/06-reporter.t` | 5 | Output formatting |
| `t/07-starlark.t` | 8 | Starlark detection, command generation |
| `t/08-glob-match.t` | 8 | Glob pattern matching |
| `t/09-plan.t` | 3 | Build plan serialisation |
| `t/10-integration.t` | 2 | End-to-end force + dry-run pipelines |

#### Configuration Files

- `Makefile.PL` — ExtUtils::MakeMaker build configuration.
- `cpanfile` — Dependency declarations (runtime: all core; test: Test2::V0).
- `BUILD` — `cpanm --installdeps --quiet . && prove -l -v t/`.

### Design Decisions

- **Blessed hashrefs** (not Moo/Moose): educational clarity, zero CPAN deps.
- **`fork()` parallelism** (not `use threads`): lighter weight on Unix; threads
  would copy the entire Perl interpreter per thread.
- **`JSON::PP`** (not Cpanel::JSON::XS): pure Perl, bundled with Perl 5.14+.
- **Inline DirectedGraph**: avoids a circular dependency on the perl-starter-packages
  spec. Will be replaced once `coding-adventures-directed-graph` is published.
- **Core modules only at runtime**: ensures `perl bin/build-tool` works on any
  standard Perl 5.26+ installation without CPAN installs.
