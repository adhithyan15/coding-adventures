# Changelog

## Unreleased - bounded reads after a git timeout on Windows (#22422)

- `gitexec._run` now starts git with `Popen` and `communicate(timeout)`.
  It no longer uses `subprocess.run`.
- **Why.** When the timeout passed, CPython's `run()` killed git. Then, on
  Windows only, it called `communicate()` again with no timeout to collect
  what was left. A process git started, such as a hook or a helper, can
  inherit the pipes and hold them open after git is gone, and that second
  read waited for as long as it lived.
- **Now.** Every platform does what `run()` already did on POSIX: kill
  git, reap it, and raise `TimeoutExpired` without reading again. A pipe
  held open after git exits also ends in `TimeoutExpired` at the timeout,
  never in a short answer.
- The security review's follow-ups:
  - On POSIX, the pipes are closed after the kill. There are no reader
    threads there, so the close cannot block. Windows still leaves them to
    its reader threads.
  - Git is killed on any exception during the read, not only on a timeout.
    `subprocess.run` did the same.
  - Missing output is reported as a failure with exit code 128. On Windows
    a failed reader thread leaves its output as `None`, even when git
    exited 0.
- **Tests.**
  - A fake git that leaves a child holding its pipes ends in
    `TimeoutExpired` within the bound, and the test kills the child
    afterwards.
  - Negative control, checked by hand rather than as a test: putting back
    `run()`'s Windows behaviour (a second `communicate()` after the kill)
    fails the test's time bound.
  - Control: a fake git that closes its pipes is read in full, exit code
    included.
  - On POSIX, a timed-out git is reaped and its pipes are closed.
  - An interrupt during the read still kills git.
  - Output that was not read, exit code 0 or not, is a failure.
  - The three tests that checked `subprocess.run`'s arguments now record
    them through a stand-in `Popen` (`_RecordingPopen`) that starts
    nothing.

## Unreleased - which git, and with what environment (#22382)

- The inside checks also look at the found file's directory, with its
  symlinks resolved, both by spelling and by identity. Suppose a `PATH`
  entry reaches the checkout through an alias outside it (`/x/link` points
  to the repository), and its git is itself a symlink back out. Before,
  that passed: neither the found spelling nor the resolved file was inside.
  The Perl port's security review found this (#22401).
- **The path is also walked the way the kernel resolves it,** one name and
  one symlink hop at a time. Every directory a name is read from must be
  outside the root by spelling and by identity.
  - **What this catches.** A chain that passes through the repository
    part-way and ends outside it (`/opt/bin/git` → `repo/tools/git` →
    `/tmp/x`). A `PATH` directory under an alias that the repository turns
    into a symlink out (`/x/link/out`, where `repo/out` → `/tmp`). Both
    passed before, yet the repository chose the program.
  - **What refuses.** A loop, a failed `lstat` or `readlink`, a junction
    or other non-symlink reparse point, or a drive-relative target.
  - **Windows link targets.** `os.readlink` returns an absolute target
    with the verbatim prefix (`\\?\C:\...`, `\\?\UNC\...`). The walk
    drops it before comparing, so the spelling check sees `C:\...` as the
    root is written. Windows CI caught this: with the prefix kept, a hop
    into the repository passed the spelling check alone. The identity
    check in `resolve_git` still refused it. Only a drive form
    (`\\?\C:\`) or a UNC server and share is rewritten. The walk refuses
    any other verbatim or device form (`\\?\Volume{...}`,
    `\\?\GLOBALROOT`, a bare `\\?\UNC`, `\\.\`). It also refuses a
    component the kernel and Win32 would read differently, the UNC server
    and share included: empty, `.`, `..`, a trailing dot or space, `/`,
    `:`, `?` or `*`, or a DOS device name (`NUL`, `nul .txt`, `COM¹`).
- `gitexec` now finds git itself, and only in absolute `PATH` entries.
  Before, it started a bare `"git"`. On Windows, process start searches
  the current directory first, which is usually the repository root.
  A relative `PATH` entry (`""`, `.`, `bin`) would also find a git
  checked into the repository. On Windows only `git.exe` is accepted: a
  `.bat` or `.cmd` would run through `cmd.exe`.
- The git that runs is the resolved file (`os.path.realpath`,
  `strict=True`). It is refused when it is, or lies under, the repository
  root. Three checks compare them, and any one of them refuses:
  - the spelling of each path, case ignored, on whole path components;
  - the paths with symlinks resolved;
  - file identity, by `os.stat` of the program and each directory above
    it.

  A path that cannot be resolved, or a stat that fails, also refuses. With
  no trustworthy git, `run_git` and `diff_commits` raise
  `FileNotFoundError`, as if git were not installed. Every caller already
  builds more in that case.
- The environment is built from nothing instead of inherited. It holds:
  - the old hardening;
  - `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null` and
    `GIT_PAGER=cat`;
  - `GIT_CEILING_DIRECTORIES` set to the parent of the resolved root, so
    git never borrows an enclosing repository;
  - `SYSTEMROOT`, on Windows only.

  A caller's `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
  `GIT_CONFIG_PARAMETERS` or `GIT_EXEC_PATH` can no longer redirect a pass
  or start a program. The operator's global `safe.directory` is no longer
  read either, as in the Go build tool (#22197). A checkout owned by
  another user now makes git refuse, and the run builds more.
- `git_env` now takes the repository root. It returns `None` when the root
  cannot be resolved, is a file-system root, or has a parent holding `:`
  or `;`. Git splits `GIT_CEILING_DIRECTORIES` at those characters, so
  such a parent would silently stop being a ceiling. The Go adapter
  refuses the same characters.
- On Windows the resolved program must itself be an `.exe`: a `git.exe`
  symlink could resolve to a `.cmd` that `cmd.exe` runs. The image is also
  passed as `executable=`, so Windows never re-parses the command line to
  choose the program.
- New tests:
  - each redirect variable is shown to move plain git's answer, and not
    the build tool's;
  - the ceiling stops at the root;
  - a git planted in the checkout, reached through `PATH`, a symlink or a
    symlinked root, is refused, and an end-to-end change list falls back
    without running it;
  - each inside check refuses on its own;
  - the program that runs is the resolved path, with exactly the built
    environment.
- Negative controls: inheriting the environment, dropping the ceiling,
  running a bare `git`, disabling the inside checks, accepting relative
  `PATH` entries, dropping the ceiling-separator check, dropping the
  Windows `.exe` check, and dropping `executable=` each fail at least one
  test.

## Unreleased - change-list answers kept apart (#21853)

- `get_changed_files` now returns `None` when git gives no usable answer
  (the diff failed, timed out, or was cut short) and `[]` only when no file
  differs. Before, both were `[]`, so a branch with no changes took the
  hash-cache fallback, and a failure looked like "nothing changed" to any
  caller that took the list at its word.
- The CLI keeps the two apart, as the Go build tool does. An empty diff says
  "no files differ" and plans nothing. Only `None` takes the hash-cache
  fallback, and its message now says that a runner without a warm cache
  rebuilds every package.
- The `ci.yml` patch classifier skipped any line starting with `--- ` or
  `+++ `, even inside a hunk, where those are a removed `-- x` or an added
  `++ x`. Such an edit went unread: a hunk of only `--- runs-on: x` and
  `+++ runs-on: y` read as "no toolchain changed" instead of a shared edit.
  Only the file header (from `diff --git` to the first `@@`) is skipped now.
- The classifier split the patch with `str.splitlines()`, which also breaks
  at `\r`, `\x0b`, `\x0c`, `\x1c`-`\x1e`, `\x85`, U+2028 and U+2029. Git
  ends lines at `\n` only, so a `ci.yml` comment holding one of those
  followed by `diff --git x` read as a new file header and hid every later
  line of the hunk: a self-hosted job with write permissions read as
  "nothing to build". The patch is now split at `\n` only (a trailing `\r`
  from a CRLF checkout is dropped). A line holding any of the other
  characters makes the patch unreadable, a full rebuild, because YAML may
  break the line there even though git does not. So does a second file
  header after a hunk, which git never writes for a one-file patch.
- Local use: an empty diff now plans nothing, so with uncommitted edits and
  no commits ahead of the base, a run builds nothing. Commit first, or pass
  `--force`.
- The grafts test made `base` and the branch's first commit each other's
  ancestors. Git walks such a cycle by commit date, so the negative control
  failed whenever a second boundary fell between the commits. The graft
  now also gives that commit `base`'s old parent, which keeps the forged
  history a chain.

## Unreleased - hardened git invocations (#21847)

- Every git command now goes through the new `build_tool.gitexec` (`run_git`, and `diff_commits` for diffs). A repository's own `.git/config` could make the change-detection diffs run programs: the `ci.yml` patch diff ran `diff.external` and textconv drivers, any command could start `core.fsmonitor`, and in a repository claiming to be a partial clone a diff lazily fetched a missing object, which runs `remote.*.uploadpack`.
- `run_git` and `diff_commits` prepend `--no-pager --work-tree=. -c core.fsmonitor=false -c core.hooksPath=/dev/null -c diff.submodule=short -c core.alternateRefsCommand= -c credential.helper= -c core.askPass= -c core.commitGraph=false -c advice.graftFileDeprecated=false`, adds `--no-ext-diff --no-textconv --submodule=short --ignore-submodules=none --no-color --text --no-relative --inter-hunk-context=0` to every `diff`, closes standard input, and overrides the environment with `GIT_NO_LAZY_FETCH=1`, an empty `GIT_ALLOW_PROTOCOL`, `GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`, `GIT_NO_REPLACE_OBJECTS=1`, `GIT_GRAFT_FILE=/dev/null` and `GIT_TEST_COMMIT_GRAPH=0`. `--no-color --text` matter because `color.diff=always` or a `-diff` attribute otherwise turns the `ci.yml` patch into lines that read as "nothing changed". `--work-tree=.` and `--no-relative` matter because `core.worktree` aimed at the checkout's parent, with `diff.relative=true`, makes every diff answer with nothing and exit 0. `--inter-hunk-context=0` matters because `diff.interHunkContext` fuses a toolchain-line hunk with a nearby shared edit, and the shared `run:` line then reads as context of a toolchain-only hunk. `GIT_GRAFT_FILE=/dev/null` matters because `.git/info/grafts` rewrites ancestry for every command, moving the merge base past committed changes so they drop out of the change list. `core.commitGraph=false` (with `GIT_TEST_COMMIT_GRAPH=0`, which would otherwise turn it back on) matters because git takes a commit's tree from `.git/objects/info/commit-graph` without checking the file's checksum, and a forged entry made the diff between two commit ids list nothing. These settings cover repository config and info files; someone who can rewrite `.git` outright (refs, loose objects) can still make a diff say less, though git still starts no program and fetches nothing. Git never fetches, not even over https: the repository picks a fetch's destination and steers its https session through `http.*` keys.
- `analyze_ci_workflow_changes` now fails closed: when the `ci.yml` patch cannot be read, the answer is a full rebuild with every toolchain. That covers a failed diff, a diff that runs past 30 seconds (a configuration include pointed at a FIFO blocks forever), a patch with a file header but no hunk (for example a mode-only change), and an empty patch (the caller asks only when `ci.yml` is in the change list). Before, an unreadable patch read as "no toolchain changed".
- A `ci.yml` edit that asks for a full rebuild now gets one. Before, the CLI printed "rebuilding everything", set `force`, and then mapped the remaining changed files to packages anyway, so a `ci.yml`-only edit produced a plan with nothing to build.
- Diffs go only through the new `gitexec.diff_commits(root, base, head, *options, paths=..., merge_base=...)`; `run_git` refuses `diff`. `diff_commits` resolves each side to a commit id (`git rev-parse --verify --end-of-options <rev>^{commit}`), takes the merge base itself, and passes git exactly two object ids, with options from a fixed list (`--no-renames`, `--name-only`, `--name-status`, `-z`, `--unified=<n>`). A diff against the working tree or the index runs `filter.<driver>.clean` on files whose cached stat looks stale, no `-c` setting can blank every driver name, and argument-shape guards proved bypassable (`-G x HEAD --`, `:/msg..x --`).
- New `tests/test_gitexec.py`: real-git tests with planted traps and a negative control for each (`diff.external`, textconv, `core.fsmonitor`, a lazy fetch through a planted upload-pack, an https remote pointed at a local listener with a cookie file aimed at a victim, and a `diff.submodule=diff` child diff), plus: each fetch-blocking variable shown to refuse the fetch on its own (and why, from git's stderr); `color.diff`, `color.ui`, `-diff` and binary-driver configs that cannot hide `ci.yml` lines (each now proves the hardened patch was read, not merely that the fail-closed fallback answered); `diff.interHunkContext` that cannot fuse hunks; a grafts file that cannot hide a commit; a forged commit-graph that cannot swap a commit's tree (each layer alone, and an inherited `GIT_TEST_COMMIT_GRAPH=1`); the FIFO timeout; fail-closed toolchain selection. A ratchet rejects any other way to start a program (`subprocess`, `os.system`/`exec*`/`spawn*`, `pty.spawn`, `asyncio.create_subprocess_*`, aliased or handed-on modules, `getattr` with a launching or non-constant name, dynamic imports, or a `["git", ...]` literal) outside `gitexec.py` and `executor.py`, across `src/` and `tools/`.
- The hardening tests hold on newer gits and for non-root users. Git 2.56 refuses a lazy fetch under `GIT_NO_LAZY_FETCH` without printing "lazy fetching disabled" and reports only the missing object, so the fetch tests prove why git failed by a stated refusal or by stderr naming the dropped object. The lazy-fetch layer test now skips only when the trap actually ran (a git without `GIT_NO_LAZY_FETCH`: before 2.44, unless backported); before, it also skipped silently on 2.56, so that layer went unchecked there. The commit-graph forger makes git's read-only file writable before writing it, so it works as a CI runner's user, not only as root (checked by running it as `nobody`, with and without the fix).

## Unreleased - raw change paths from git

- The revisions are closed with `--`, so files committed under the same names as the revisions can no longer make `git diff` refuse to answer.
- Change detection now reads `git diff --no-renames --name-only -z`, so paths arrive as raw, NUL-terminated bytes. Before, git C-quoted any path holding non-ASCII bytes, `"`, `\` or a control character; the quoted text matched no package prefix and the owning package was silently not selected (#20999).
- A rename now lists its old path as well as its new one, so the package a file left is rebuilt too.

## Unreleased - Dart DT18 hash-map input binding

- Replay the exact Dart hash-map repository-corpus case through the production selector and validate the merged canonical corpus.

## Unreleased - fixed-point repository input selection

- Added exact fixed-point Warrant and Q16.16 corpus routing plus the exact Cargo configuration, workspace manifest, and lockfile consumer relation to process-free diff selection. Nearby lookalikes remain unselected.

All notable changes to this project will be documented in this file.

## Unreleased - BUILD-001 registry update

- Source-input registry and repository boundary updated for BUILD-001 (generated wasm artifacts are built, not committed): `code/packages/rust/engram-wasm/pkg/engram_engine.wasm` is no longer an exact package input of `rust-engram-wasm-build-inputs`, and `visicalc-html/vendor/spreadsheet-engine-wasm.js` is no longer a cross-package input of the Deno VisiCalc boundary. Registry digest is now `8f3d9ee3...`, boundary digest `ec516870... (combined with the #19050 TypeScript boundary sync)`.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

### Added

- A pure Python CI-gate selection operation now consumes caller-materialized
  registry and change snapshots, replays the full ten-case neutral corpus, and
  emits every sorted gate verdict with stable `run_` output names.
- Registry and portable-glob validation precede all run-all escapes; a
  deduplicated, Unicode-scalar match-work preflight rejects over-ceiling
  operations before any matcher call and never returns partial verdicts.

### Changed

- Rust dependency names are deduplicated with a set rather than a list scan,
  so a manifest naming many crates costs time linear in its size (security
  review, round 2).
- Source hashing now consumes an installed, byte-identical projection of the
  checked 23-language source-input registry. All seven selector roles apply
  with exact package/site scoping and declared-source precedence; unknown
  language identifiers fail before file enumeration.
- Native adoption tests compare the complete installed projection and digest
  with the neutral registry and run the production collector against every
  package-local source-collection case. A deterministic sync command rejects
  stale package data before release.
- The registry collector bounds source enumeration, glob work, and content
  bytes and rejects ambiguous names, linked or hardlinked inputs, and
  non-regular sources before incorporating their bytes into a digest.
- Source hashing now follows the 27-component neutral generated-directory
  registry, pruning exact lowercase `blib` while retaining `Blib` and
  `blib-example` in both extension and declared-source modes.

### Fixed

- Cargo link-table security fixes. Inline values continuing onto later lines
  are joined in linear time: a `_TomlBracketScanner` carries the bracket
  depth, the open string's delimiter and a pending escape from line to line
  (so a string left open at a line end still continues after the joining
  space), and the pieces are joined once, instead of rescanning the growing
  value for every appended line, which was quadratic. Quoted field and
  sub-table keys (`a = { "path" = "../a" }`, `'package' = "..."`) are read as
  the bare key, compared verbatim and case-sensitively, per the amended
  contract. A Cargo path entry that resolves to the crate itself is now
  `DependencySelfEdgeError` (`DEPENDENCY_SELF_EDGE`, repository-relative
  manifest; the CLI exits 2) instead of a silently drawn self-loop. The
  `[package]` `name` reader uses `[ \t]*` instead of a multi-line `\s*`,
  which was quadratic in a run of blank lines. Tests: the 11 new one-shape
  cases (57), a 20,000-line continuation, 100,000 blank lines before the
  name, and self-edges by alias, by name and from a target table.
- Rust resolution now reads path dependencies from `[build-dependencies]`,
  `[build_dependencies]` and every `[target.<cfg>.…]` form of the three link
  tables, not just the top-level `[dependencies]`, and reads the
  `[dependencies.<name>]` sub-table form. A change to a crate used only by a
  build script or on one target now rebuilds its dependents. This implements
  the Rust line procedure of `code/specs/build-tool-conformance.md`: headers
  are split into dotted-key segments outside strings (quoted cfgs stay one
  segment, table names compare case-sensitively, `[[...]]` and malformed
  headers end the table); comments are stripped outside strings; inline
  values whose arrays continue onto later lines are joined; `path` and
  `package` field keys must be exact and hold one non-empty string; names are
  ASCII-lowercased and deduplicated. Dev-dependencies (every form),
  `[patch]`, `[replace]`, `[workspace]` and registry entries add no edge.
- The old reader counted any `[dependencies]` line mentioning `path`, so
  `gamma = { version = "1", features = ["path"] }` drew an edge, and it looked
  up the entry key instead of a `package` rename. Both are fixed.
- The declared Cargo `[package]` `name` is now a known Rust name alongside the
  directory name, as the contract and the other fronts require.
- Tests: the 46 one-shape cases of the Go reference
  `TestCargoLinkDependencyNames`, duplicate collapse, the declared-name alias,
  and the shared `resolution-rust-field-aware.json` fixture (edges and
  affected closure). The reader returns the same dependency names as the Go
  reader for all 1,650 tracked `Cargo.toml` files.

## [0.3.18] - 2026-09-27

### Added

- **Process-free graph core**: immutable native inputs now produce canonical
  dependency edges and deterministic prerequisite-first levels across the
  complete eight-case language-neutral graph roster, with empty output on a
  stable cycle result.
- **Closed diff selection**: immutable package, path, dependency, forced-seed,
  and repository-boundary snapshots now produce exact changed, affected, and
  prerequisite-only package sets across all eleven neutral cases.
- **Bounded match preflight**: strict-glob selection charges the complete
  Unicode-scalar pattern/path cross product before the first matcher call,
  allowing exactly 50,000,000 units and returning an empty stable result above
  the operation-wide ceiling.

## [0.3.17] - 2026-09-27

### Fixed

- **Bounded portable glob matching**: path and segment matching now use
  iterative dynamic programming, so alternating globstar near misses visit
  each path-state pair once instead of recursively revisiting suffixes.
- **Host-independent character classes**: the matcher now parses Unicode
  scalar literals, negation, ranges, and bracket/hyphen edge cases directly.
  Descending ranges and ambiguous class operators fail closed without
  inheriting host regular-expression behavior.
- **Whole-list validation**: diff selection and source hashing now validate
  every declared glob before inspecting candidates, so a matching earlier
  pattern or an empty candidate set cannot mask a rejected later pattern.
- **Linear unmatched-bracket parsing**: closing bracket positions are indexed
  once, preventing literal `[` runs from repeatedly scanning the same suffix.

## [0.3.16] - 2026-08-30

### Fixed

- **Portable dependency digests**: transitive dependency hashes now sort and
  frame each UTF-8 package identity with the decoded 32-byte SHA-256 digest,
  matching the language-neutral hashing-v1 oracle instead of concatenating
  digest hex strings.
- **Portable combined digests**: package and dependency digests can now be
  combined from their raw 32-byte values. Missing or noncanonical dependency
  hashes fail closed with stable diagnostics that do not echo digest content.
- **Shared oracle coverage**: the missing, hit, and corrupt hashing-cache
  fixtures now directly verify exact empty/dependency and combined digests,
  with adversarial coverage for ordering, identities, ambiguous boundaries,
  invalid values, and caller-owned inputs.
- **Discovery-order independence**: normal and plan-file CLI execution now
  compute the complete package-digest map before dependency hashing, so a
  dependent that sorts before its prerequisites still receives every required
  digest.

## [0.3.15] - 2026-08-30

### Fixed

- **Portable OCaml source hashing**: extension and declared-source collection
  now include `.ml`, `.mli`, and `.opam` inputs plus exact `.ocamlformat`,
  `dune`, and `dune-project` metadata while retaining applicable `.opam`
  manifests independently of declared globs and preserving the complete
  generated-component and no-follow boundaries.
- **Unambiguous path-aware digests**: package hashes now frame normalized
  repository-relative UTF-8 paths with unsigned 64-bit content lengths and
  exact raw bytes, so they match the shared hashing-v1 oracle and same-content
  renames invalidate caches without incorporating absolute paths or host
  metadata.
- **Race-resistant source reads**: hashing now rejects linked components across
  the complete lexical path. POSIX uses retained no-follow directory opens;
  Windows retains non-delete-sharing component handles, rejects reparse
  attributes through the package root, and binds the final handle to the exact
  lexical source path.

## [0.3.14] - 2026-08-30

### Fixed

- **Generated-directory source hashing**: extension and declared-source walks
  now prune the complete 26-component generated, dependency, VCS, cache, and
  temporary directory registry by exact case-sensitive name before matching
  files.
- **Source-directory preservation**: similarly named source components such as
  `_Build`, `_build-example`, `Dist-newstyle`, and
  `dist-newstyle-example` remain hash inputs, while directory and file symlinks
  plus Windows junction/reparse attributes are excluded before matching or
  opening files.

## [0.3.13] - 2026-08-30

### Fixed

- **Exact Dune output exclusion**: package discovery now prunes only the
  case-sensitive `_build` component while retaining `_Build` and
  `_build-example` source directories.
- **OCaml registry evidence**: the Python engine now classifies the emerging
  OCaml package and program buckets and consumes their records from the shared
  language-registry fixture without adding OCaml to the established-lane
  denominator.

## [0.3.12] - 2026-08-30

### Added

- **Extra CI toolchain declaration conformance**: a pure bounded native
  evaluator now independently consumes all 11 language-neutral toolchain
  snapshots, including platform BUILD-front precedence, selected and forced
  scheduling, complete canonical flags, and stable unsupported diagnostics.
- **Byte-exact inert metadata parsing**: declarations use encoded UTF-8 byte,
  logical-line, and aggregate ceilings plus exact LF/CRLF grammar while the
  module remains free of filesystem, Git, process, environment, network, and
  execution authority.

## [0.3.11] - 2026-08-25

### Added

- **Orphan-crate validation conformance**: the Python validator now consumes
  all four language-neutral orphan snapshots and derives runnable ancestor
  coverage, closest empty BUILD diagnostics, invalid and stale exemptions,
  and active `PENDING` debt from inert records only.
- **Portable redacted policy checks**: exemption paths use pinned Unicode 17
  NFC and full-casefold identity, exact case-sensitive artifact and snapshot
  joins, Python-compatible canonical diagnostic ordering, and fixed-ledger
  redaction without adding filesystem, Git, process, environment, or network
  authority.

## [0.3.10] - 2026-08-25

### Added

- **Pinned Unicode policy tables**: tracked-artifact NFC, NFKC, full default
  folding, and root full-uppercase now use source-embedded Unicode 17.0.0 data
  generated from hash-verified Unicode Consortium inputs instead of the host
  Python runtime's Unicode database. Wheel and source-distribution metadata now
  declare the mixed MIT and Unicode-3.0 licensing and include the full Unicode
  License v3 notice.

## [0.3.9] - 2026-08-25

### Fixed

- **Trailing empty tracked paths**: reject both slash and backslash trailing
  separators as `EMPTY_SEGMENT` after normalization, matching the shared
  portable-path contract without disclosing the hostile input.

## [0.3.8] - 2026-08-24

### Added

- **Tracked-artifact validation conformance**: the Python validator now consumes
  all five language-neutral `tracked_artifact_absence` cases, including exact,
  nested, separator-normalized, case-folded, and Unicode compatibility aliases
  of `node_modules`, the 512/513 Unicode-scalar boundary, scalar-ordered
  diagnostics, and full-uppercase Windows reserved basenames.
- **Closed redacted failures**: unsafe raw paths produce only the stable
  `TRACKED_ARTIFACT_PATH_INVALID` diagnostic at `repository`; safe forbidden
  paths produce `TRACKED_ARTIFACT_FORBIDDEN` in canonical order. Entry-kind
  metadata remains inert and grants no Git, filesystem, or process authority.

## [0.3.7] - 2026-08-13

### Fixed

- **Atomic repeated plan emission**: `write_plan` now publishes through the
  platform replace-if-present primitive, so a second `--emit-plan` to the same
  path succeeds on Windows instead of failing with `WinError 183`.
- **Failure cleanup contract**: a failed replacement preserves the previously
  published destination and removes the exclusively created writer-owned
  sibling temporary file on a best-effort basis, including after a staging
  write failure.
- **Shared overwrite fixture**: Python consumes the language-neutral
  `plan/replace-existing` case on Windows and POSIX.

## [0.3.6] - 2026-08-12

### Fixed

- **Field-aware Dart resolution**: root `pubspec.yaml` files now contribute
  only direct keys from `dependencies` and `dev_dependencies`, while nested
  `path`, `git`, `url`, `ref`, and `sdk` source metadata remains inert.
- **Closed Dart aliases**: directory snake-case, the legacy
  `coding_adventures_` prefix, and the exact unquoted root `name` value resolve
  only to already discovered Dart packages; ambiguous, unknown, duplicate, and
  self references cannot create edges.
- **Safe Dart filter and toolchain**: `--language dart` now preserves package
  and program identities, skips generated `.dart_tool` trees, and maps to
  Dart-aware CI workflow markers.

## [0.3.5] - 2026-08-12

### Fixed

- **Field-aware .NET resolution**: C#, F#, and shared dotnet programs now
  resolve only literal `ProjectReference Include` paths from root project
  files against already discovered project identities, without reading or
  following referenced targets.
- **Closed XML and MSBuild grammar**: comments, CDATA, processing instructions,
  namespaces, entity-escaped attributes, properties, globs, absolute paths,
  unknown targets, nested test projects, self-references, and duplicates cannot
  create dependency edges.
- **Safe C# and F# filters**: `--language csharp` and `--language fsharp` now
  share the canonical discovery registry, preserve program identities, and map
  to the existing `dotnet` CI toolchain.

## [0.3.4] - 2026-08-11

### Fixed

- **Safe Haskell and JVM filters**: `--language haskell`, `java`, and `kotlin`
  now share the canonical language registry after their Cabal and Gradle
  resolvers became field-aware.
- **Canonical discovery buckets**: language inference now accepts only the
  direct `packages/<language>` and `programs/<language>` buckets instead of
  borrowing a later path component, and skips generated Cabal
  `dist-newstyle` trees.
- **Program identity preservation**: discovered programs retain the
  `<language>/programs/<name>` identity, keeping same-named packages and
  programs distinct and matching the language-neutral discovery corpus.

## [0.3.3] - 2026-08-11

### Fixed

- **Field-aware Cabal resolution**: exactly one root manifest contributes
  dependencies, and only `build-depends` fields are scanned. Directory,
  legacy-prefixed, and declared package names resolve inside the Haskell scope.
- **Lexical Gradle composite resolution**: multiline `includeBuild` calls are
  parsed outside nested comments and unrelated strings, normalized without
  opening targets, and matched only to discovered Java or Kotlin roots.
- **Shared adversarial conformance**: Python now consumes the strengthened
  Haskell, Java, and Kotlin fixtures, including wrong-BUILD affected-closure
  assertions; the Go oracle consumes the same fixture revisions.

## [0.3.2] - 2026-08-10

### Fixed

- **Ecosystem-scoped dependency aliases**: dependency manifests now resolve
  against one alias table per language, preventing a same-spelled package in a
  different ecosystem from redirecting a local dependency edge or selecting
  the wrong BUILD commands.
- **Qualified cross-language BUILD edges**: exact `# build-tool: deps=` package
  identities remain supported without reopening ordinary cross-ecosystem alias
  matching. Duplicate, unknown, and self references are ignored deterministically.
- **Shared adversarial conformance**: Python and Go consume the same 58th
  language-neutral case covering Lua, Perl, Python, Haskell, and a deliberate
  qualified cross-language bridge.

## [0.3.1] - 2026-08-02

### Fixed

- **Deterministic metadata decoding**: Lua rockspec dependency resolution now
  requires UTF-8 and returns `METADATA_INVALID_UTF8` with package and manifest
  identity instead of exposing a host-specific `UnicodeDecodeError` traceback.

## [0.3.0] - 2026-03-29

### Added

- **TypeScript dependency resolution**: `_parse_typescript_deps()` parses `package.json` for `@coding-adventures/` scoped dependencies. `_build_known_names()` now maps TypeScript packages to their npm scoped names.
- **Rust dependency resolution**: `_parse_rust_deps()` parses `Cargo.toml` `[dependencies]` sections with `path =` references. `_build_known_names()` maps Rust packages to their crate names.
- **Swift dependency resolution**: `_parse_swift_deps()` parses `Package.swift` `.package(path: "../dep-name")` references. `_build_known_names()` maps Swift packages to their directory names.
- **Library-over-program priority** in `_build_known_names()`: when a library package and a program share the same ecosystem dependency name, the library entry takes priority. Prevents self-loop dep resolution for programs that depend on their own library.
- **Elixir enhancement**: `_build_known_names()` now reads the actual `app:` atom from `mix.exs` in addition to the convention-based name, ensuring accurate cross-package resolution.
- **`build_content` field** on `Package` dataclass: raw BUILD file text, populated during discovery, for Starlark detection in CLI.
- **Starlark evaluation step** in CLI (`cli.py`): after discovery, Starlark BUILD files are evaluated via `starlark_evaluator.py` to extract declared targets, sources, and build commands.
- **Expanded `--language` choices**: now includes `typescript`, `rust`, `elixir`, `lua`, `perl`, `swift` in addition to `python`, `ruby`, `go`.
- **`--detect-languages` standalone mode**: outputs `needs_<lang>=true|false` for all languages when used without `--emit-plan`. Writes to both stdout and `$GITHUB_OUTPUT`.
- **`ALL_LANGUAGES` constant**: canonical ordered list of all supported languages.
- **`SHARED_PREFIXES` constant**: narrows shared-file detection from any `.github/` path to only `.github/workflows/ci.yml`, avoiding full rebuilds for deployment-only workflow changes.
- **`_expand_affected_set_with_prereqs()`**: ensures transitive prerequisites of affected packages are also scheduled. Prevents failures on fresh CI runners where prerequisite BUILD steps materialize local dependency state.
- **`DirectedGraph.affected_nodes()`**: returns changed packages plus all their transitive dependents.
- **`DirectedGraph.edges()`**: returns all directed edges as (from, to) tuples for plan serialization.

### Fixed

- **Language detection output**: `_output_language_flags()` now uses `needs_<lang>` prefix (matching Go build tool) instead of `need_<lang>`. Also writes to `$GITHUB_OUTPUT` for GitHub Actions integration.
- **Shared-file detection**: narrowed from `startswith(".github/")` to exact match against `SHARED_PREFIXES` to avoid spurious full rebuilds on deployment workflow changes.

## [0.2.0] - 2026-03-22

### Added

- **Glob matching module** (`glob_match.py`): Pure string-matching glob utility supporting `**` (zero or more directory segments), `*`, `?`, and literal patterns. Used for strict input filtering and source file resolution.
- **Strict input filtering in git diff**: `map_files_to_packages()` now accepts optional `packages` parameter. For Starlark packages with `declared_srcs`, only files matching declared source patterns (or BUILD files) trigger rebuilds. Non-source file changes (README, CHANGELOG) no longer cause spurious rebuilds.
- **Build plan module** (`plan.py`): Serializes/deserializes build plan as versioned JSON (`schema_version: 1`). Supports `write_plan()` and `read_plan()` with version checking and forward compatibility.
- **`--emit-plan` CLI flag**: Writes build plan JSON to a file and exits.
- **`--plan-file` CLI flag**: Reads a previously emitted build plan, skipping discovery/resolution/diff.
- **`is_starlark`, `declared_srcs`, `declared_deps` fields** on `Package` dataclass for Starlark BUILD file support.

### Fixed

- **Windows path normalization**: `map_files_to_packages()` normalizes backslash paths to forward slashes for consistent prefix matching against git diff output.

## [0.1.0] - 2026-03-18

### Added
- Initial implementation of the monorepo build tool
- Package discovery via recursive DIRS/BUILD file walking
- Platform-specific BUILD file support (BUILD_mac, BUILD_linux)
- Dependency resolution from pyproject.toml (Python), .gemspec (Ruby), go.mod (Go)
- SHA256-based file hashing for change detection
- JSON-based build cache with atomic writes
- Parallel execution via ThreadPoolExecutor, respecting dependency order
- Dependency-skip propagation: if a package fails, dependents are skipped
- Build report with status summary table
- CLI with --root, --force, --dry-run, --jobs, --language, --cache-file options
- Auto-detection of repository root via .git directory
- Test fixtures for simple (single package) and diamond (A->B->D, A->C->D) topologies
