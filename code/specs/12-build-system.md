# 12 — Build System

## Overview

The build system discovers, resolves, and builds packages across a
multi-language monorepo. The Go implementation is the primary tool used in CI
and is currently the broadest operational reference.

Executable front doors also exist in C#, Elixir, F#, Haskell, Lua, Perl,
Python, Ruby, Rust, Swift, and TypeScript. Dart, Java, and Kotlin are established
package lanes that still need build-tool implementations. F# currently delegates
to the C# engine. C and C++ are emerging lanes, and OCaml is planned as an
emerging lane.

These implementations are not yet feature-identical. Observable portable
behavior is defined by [the build-tool conformance
contract](build-tool-conformance.md), not by directory presence or this
architecture overview.

The build system is not part of the computing stack — it is the infrastructure that builds and tests the stack.

## Design Goals

1. **Incremental**: Only rebuild packages that changed (via git diff or hash comparison).
2. **Parallel**: Independent packages build concurrently.
3. **Multi-language**: The primary tool discovers every established
   implementation lane and the explicitly supported emerging lanes.
4. **Zero configuration**: Packages are discovered automatically from the directory tree.
5. **Deterministic**: Same inputs always produce the same build plan.

## Package Discovery

### Algorithm

The build system discovers packages by recursively walking the directory tree looking for BUILD files. A directory containing a BUILD file is a package. The walk skips known non-source directories for performance.

```
function discover(directory):
    if directory.name in SKIP_LIST:
        return                          # ignore junk directories

    if BUILD file exists in directory:
        register as package             # leaf node — don't recurse deeper
        return

    for each subdirectory in directory:
        discover(subdirectory)          # recurse
```

This is the same approach used by Bazel, Buck, and Pants. It requires no configuration files to route the walk — the presence of a BUILD file is sufficient.

### Skip List

The following directory names are skipped during discovery. They are known to contain non-source files that should never be treated as packages:

```
.git            # version control
.hg             # Mercurial
.svn            # Subversion
.venv           # Python virtual environments
.tox            # Python tox environments
.mypy_cache     # mypy type checker cache
.pytest_cache   # pytest cache
.ruff_cache     # ruff linter cache
__pycache__     # Python bytecode cache
node_modules    # Node.js dependencies
vendor          # vendored dependencies (Go, Ruby)
dist            # build output
build           # build output
target          # Rust/Java build output
.claude         # Claude Code worktrees and config
Pods            # CocoaPods (iOS)
```

### BUILD File Format

A BUILD file is a plain text file containing shell commands, one per line. Blank lines and lines starting with `#` are ignored. The commands are executed sequentially in the package's directory.

```
# Example BUILD file for a Python package
uv venv --quiet --clear
uv pip install -e ".[dev]" --quiet
.venv/bin/python -m pytest tests/ -v
```

```
# Example BUILD file for a Go package
go test ./... -v -cover
```

```
# Example BUILD file for a Rust package
cargo test -p logic-gates -- --nocapture
```

### Platform-Specific BUILD Files

Platform-specific shell files take precedence over shared Unix, Starlark, and
generic fallbacks. The canonical order is specified and tested in
`build-tool-conformance.md`. In particular, a Windows `BUILD_windows` override
must win over a Starlark plan; current implementations that do otherwise are
non-conforming.

An override is a complete standalone recipe, not a patch applied to the
canonical `BUILD`. It must therefore preserve every canonical repository-local
prerequisite and install the complete closure in dependency order before
building the package itself.
The Go build tool reads `# build-tool: deps=...` from the selected front only;
it does not inherit that declaration from the shared `BUILD`. A platform
override must therefore repeat every repository dependency needed by its
recipe. Selection tests for a package with declared sibling dependencies must
feed the selected platform content through the dependency resolver and assert
that the required edges remain present.
Lua packages whose canonical recipe installs sibling rocks require a
`BUILD_windows` recipe with the same sibling closure, Windows path and redirect
syntax, and equivalent dependency-resolution hardening. Each BUILD line runs
in a separate shell process, so no prerequisite may rely on a previous line's
working-directory change.

#### `BUILD_windows` lines are `cmd` syntax

Every non-comment line of a `BUILD_windows` file runs as its own `cmd /C
<line>` process, started in the package directory (the Go reference tool's
`executor.shellCommandForOS`; the only translation it applies first is a
leading POSIX `VAR=value cmd` prefix, rewritten to `set "VAR=value"&& cmd`).
It is not `sh -c`, not a batch file and not PowerShell. A `BUILD_windows` line
must therefore use `cmd` syntax:

| Need                     | POSIX (`BUILD`)                     | `cmd` (`BUILD_windows`)                    |
|--------------------------|-------------------------------------|--------------------------------------------|
| discard output           | `>/dev/null 2>&1`                   | `>nul 2>nul` (or `>nul 2>&1`)              |
| is a tool on PATH?       | `command -v swift >/dev/null`       | `where swift >nul 2>nul`                   |
| does a file exist?       | `[ -f x ]`                          | `if exist x (...)`                         |
| is a variable set?       | `[ -n "$X" ]`, `${X:-}`             | `if defined X (...)`, `%X%`                |
| expand a variable        | `$X`, `${X}`                        | `%X%`                                      |
| conditional / loop       | `if ...; then ...; fi`, `for ...; do ...; done` | `if ... (...) else (...)`, `for %i in (...) do ...` |

POSIX constructs are allowed only inside an explicit POSIX-shell hand-off on
that line, `bash -c "..."` or `sh -c "..."` (GitHub's Windows runners provide
Git Bash), where the double-quoted payload belongs to that shell. Text inside
any double-quoted argument is the receiving program's business, so
`python -c "import os; print(os.devnull)"` or `perl -e "print $x"` is fine.
The parts of a hand-off line outside its quoted payload are still `cmd`'s:
`bash -c "..." >/dev/null` fails, because `cmd` opens the redirect target.
Single quotes are not quotes to `cmd` (it still splits `bash -c 'a && b'` at
the `&&` and redirects at a `>` inside them), so a hand-off payload must be
double-quoted.

A Python `unittest discover` command in `BUILD_windows` must use a Windows
`PYTHONPATH` list separator (`;`) and cmd-recognized double quotes around a
file-pattern argument. The selected command must discover at least one test;
zero discovered tests are a build failure, never a skip or a passing result.
The regression check must verify that platform discovery selects the
`BUILD_windows` override and that its pattern finds the package's test files.

#### Test controllers must bind the exact local revision

The scalar-affine VM experiment's ordinary source-test command uses a small
cross-platform test runner. Before importing or discovering tests, that runner
must read the repository's actual `HEAD` with `git rev-parse --verify
HEAD^{commit}` (without a shell), validate a 40-character lowercase object ID,
and provide it as `NN59_LOCAL_SOURCE_REVISION` to the child test process. If a
caller already supplied that variable, the runner must reject a mismatch; it
must not trust a label or invent a revision. It must preserve the separate,
explicitly selected `NN59_INSTALLED_PROFILE` input and must fail if discovery
selects zero tests.

The Git probe must be bound to the repository containing the runner. Git
environment variables can redirect even a `git -C <root>` command to another
repository, so the probe must remove all `GIT_*` variables case-insensitively
from its child environment while retaining ordinary process inputs. The
runner's own repository root comes from its resolved file path; it must not
accept a caller-selected alternate root.

The test controller's temporary Git fixtures follow the same isolation rule.
Every Git subprocess started by the local runner tests must receive a child
environment with all `GIT_*` names removed case-insensitively. A regression
must select an alternate temporary caller repository through ambient
`GIT_DIR`/`GIT_WORK_TREE`, create a second temporary fixture, and prove that
the fixture commit is created in its own directory while the caller's HEAD,
config and working tree remain unchanged. The test must not use the shared
checkout as the redirected caller repository.

`NN59_LOCAL_SOURCE_REVISION` identifies the checked-out commit only. It does
not attest that a dirty working tree equals that commit. The local controller
records hashes for its consumed source files, including changed working-tree
bytes, and its result remains `LOCAL_DEVELOPMENT`; neither the commit ID nor
those hashes establish a public producer, release, or source-attestation
claim. The Unix and Windows BUILD fronts must invoke the same runner so the
exact-revision precondition is consistent across platforms.

The failure mode is quiet, which is why this is validated rather than left to
CI. `where swift >/dev/null 2>/dev/null && swift test || echo skipping` never
fails: `cmd` cannot open `/dev/null`, so the guarded command never runs and the
line always falls through to the `echo`, silently turning a test run into a
skip. Constructs such as `command -v` or `if [ ... ]; then` fail loudly ("-v
was unexpected at this time"), but only when a pull request happens to rebuild
that package on Windows, which for a leaf package can be months after the line
was written.

**Validator rule `windows-posix-syntax`.** `--validate-build-files` reads every
package's `BUILD_windows` directly, on every host, and rejects a line that
uses, outside double-quoted text (which is where a `bash -c "..."` hand-off's
payload lives), any of these POSIX-only constructs:

- `/dev/null`;
- `command -v`;
- `$(...)` command substitution (including `$((...))` arithmetic);
- `${...}` parameter expansion;
- a `[` or `[[` test, as a word of its own;
- the shell keywords `then`, `fi`, `do`, `done` or `esac` directly after a
  `;` (POSIX requires a separator there; `cmd`'s own `for ... do` has none).

The diagnostic names the file, the 1-based line number, the construct and its
`cmd` alternative. Blank lines, `#` comment lines and `rem` lines (a `cmd`
no-op) are not checked. Shared `BUILD` files are not checked by this rule.
The Go reference tool implements it (`internal/validator/windows_posix_syntax.go`);
it has no neutral conformance fixture yet.

### Language Inference

The package's language is inferred from its directory path. The build system scans path components for known language names:

| Classification | Path components |
|---|---|
| Established implementation | `csharp`, `dart`, `elixir`, `fsharp`, `go`, `haskell`, `java`, `kotlin`, `lua`, `perl`, `python`, `ruby`, `rust`, `swift`, `typescript` |
| Emerging implementation | `c`, `cpp`; later `ocaml` |
| Shared execution/build buckets | `dotnet`, `wasm`, `starlark` |

For example, `code/packages/python/logic-gates` yields language `python`. If no known language component is found, the language is `unknown`.

### Package Naming

A package's qualified name is `{language}/{dirname}`. For example:

- `code/packages/python/logic-gates` → `python/logic-gates`
- `code/packages/go/directed-graph` → `go/directed-graph`
- `code/packages/rust/arithmetic` → `rust/arithmetic`

## Dependency Resolution

The build system parses language-specific metadata files to discover inter-package dependencies:

| Language | Metadata file    | Dependency prefix           |
|----------|------------------|-----------------------------|
| Python   | `pyproject.toml` | `coding-adventures-`        |
| Ruby     | `*.gemspec`      | `coding_adventures_`        |
| Go       | `go.mod`         | module path contains repo   |
| TypeScript | `package.json` | `@coding-adventures/`       |
| Rust     | `Cargo.toml`     | workspace member path       |
| Elixir   | `mix.exs`        | `:coding_adventures_`       |
| Mosaic   | `mosaic-package.toml` | `[dependencies]` key = directory basename or `[package].name` |

Dependencies on external packages (not in the monorepo) are silently ignored.

A Rust (or, in the Go tool, WASM) package's edges come from `path` entries in
every Cargo table that links into or builds the crate: `[dependencies]`,
`[build-dependencies]` (and the legacy `build_dependencies`), and the same
tables under `[target.<cfg>.…]` for every cfg, as a union over all targets
because CI builds on several hosts. Entries are read both as inline tables
(`name = { path = "..." }`, whose arrays may continue onto later lines) and as
`[<table>.<name>]` sub-tables with a `path = "..."` key; a quoted `package`
field renames the dependency. A field or sub-table key may be bare or quoted
(`"path" = "..."` is the `path` key, as Cargo reads it). Before
2026-11-01 only the top-level `[dependencies]` table was read, so a change to
a build or target-specific dependency rebuilt and re-tested none of its
dependents: `paint-metal`, `paint-vm-cairo` and `paint-vm-direct2d` under the
barcode crates, the sandbox crates under the chief-of-staff launchers, and
`grammar-tools` under the lexers' and parsers' build scripts were all missed.
`[dev-dependencies]` in every form are not edges; they are test triggers (see
below). The exact line-reading procedure, including the out-of-scope TOML
shapes, is the cross-implementation contract in `build-tool-conformance.md`.
That procedure is lenient, so in the Go tool the strict test-trigger reader
below also screens these link tables of every Rust and WASM package and stops
the plan on any shape the procedure does not model. The edge reader carries
its own limits (a manifest that is not a regular file or exceeds 1 MiB, or one
entry continuing past 256 lines or 64 KiB, stops the plan), because it runs
before that reader. A dependency that resolves to the package itself is a
`DEPENDENCY_SELF_EDGE` error, never a self-loop.

Mosaic is a domain language, not an implementation lane, so only the Go
reference tool resolves it (the conformance contract does not require the
other build-tool implementations to). Only the keys of the root
`[dependencies]` table are
candidates; the requirement string is version data. Lookup is scoped to
Mosaic packages, and
self-references are dropped. A key without the `mosaic-pkg-` prefix also
depends on `mosaic-pkg-<key>`, matching the resolver's directory locator. Because a
missed edge silently skips a dependent's tests, the reader fails closed: a
manifest outside the plain subset it reads (any root-level key; any table
header other than a one-part `[package]`, `[dependencies]`, `[components]`,
`[kernel]`, `[styles]`, `[app]`, `[host_assets]` or `[host_effects]`; a
quoted or dotted key, or a non-string value, in `[package]` or
`[dependencies]`; a multi-line string; any backslash), a manifest that is not a regular file or exceeds 1 MiB, and two Mosaic
packages (libraries or apps) claiming one name are errors that stop the plan.
A leading UTF-8 byte-order mark is stripped, as TOML allows. The resolver builds a directed graph where an edge from A to B means "B depends on A" (A must build before B).

### Edges into Rust from other languages (Go tool)

A package of another language may build Rust code from source: a native
extension, a NIF, or a client that drives a Rust binary. Its own ecosystem's
metadata cannot name a crate. `# build-tool: deps=rust/<crate>` declares such
an edge, and a missing one is silent: the package is neither rebuilt nor
retested when the crate changes. The Go tool therefore also infers it, for
every package whose language is not `rust`:

* **Manifest rule.** Every `path = "..."` of every `Cargo.toml` the package
  owns (nested ones included; build-output directories and other packages'
  directories excluded) that lands in a `rust` package is an edge. The root
  manifest's `dev-dependencies` are not edges, since they are already test
  triggers; a nested manifest's are, since nothing else reads them.
* **Command rule.** Every `cargo` command in any BUILD front of the package,
  whichever platform it is for, follows `--manifest-path`, or the directory the
  command runs in after `cd`; in a Rust workspace, each `-p`/`--package`.
  `$REPO_ROOT`, `${REPO_ROOT}` and `$(git rev-parse --show-toplevel)` are the
  repository root. Words after `--` are not read. A target in another package
  is an edge to that package.
* **Crates that are no package** (such as the JNI bridges BUILD-EXEMPTIONS
  excludes). The crate's own path entries become the caller's edges, followed
  through further such crates, and the crate's directory becomes the caller's
  input: a change in it selects the caller, and it is part of the caller's
  cache hash.
* **Fail closed.** The run stops when a cargo command names a crate that does
  not exist, names the workspace with no `-p` (with or without `--workspace`),
  runs where there is no crate, or has a directory or manifest held in a
  variable other than the ones above. It also stops on a crate outside the
  repository or reached through a symbolic link, on `cargo --path` or
  `cargo -C`, and on cargo named by a variable (`$CARGO`, `${CARGO:-cargo}`).

Inference only adds edges. An inferred crate needs no sibling reference under
BUILD Validation: cargo compiles it from source. Not inferred, so still to be
declared: cargo run by a script that BUILD calls. Residual: a package whose
only Rust input is a crate that is no package and has no path dependency on a
package gets no Rust edge (none exists today). Cargo under another name is
refused only when it reads as one: a variable or `cross`, directly followed by
a cargo subcommand, with `-p`, `--package` or `--manifest-path`. Any other
wrapper (a script, an alias, `cargo-zigbuild` run directly), or a variable
building the current directory with no such flag (other than `$CARGO`), is not
seen.

**BUILD files are read as untrusted input.** The Go tool reads only a regular
file of at most 1 MiB. A BUILD front of a discovered package that is a link, a
pipe, a device or larger stops the run, naming the file.

**A declared name must exist.** In the default plan, a
`# build-tool: deps=` name that matches no discovered package, in any BUILD
front of any package, stops the run. It was previously dropped, so renaming a
package removed its edges without an error. The directive is one line. The
closed-language plan keeps excluding such packages instead.

### Packages hashed whole (Go tool)

A package's cache hash normally covers the files its language's row of the
source-input registry selects. Two kinds of package have no row, so the Go tool
hashes every file in their directory, which can only rebuild too often:

* `awk`, a language the Go tool discovers under `code/packages/awk` and
  `code/programs/awk`. It is not a CI toolchain (a change to such a package
  asks for Rust, which its BUILD uses) and it is not in the neutral registry.
* fixture packages: an `unknown` package below `code/fixtures/`, such as
  checked test data with a BUILD that validates it.

Build-output directories are still skipped. A symbolic link is refused, since
skipping it would leave what it names out of the hash. Every other
unclassified package is still refused with `HASH_PACKAGE_FAILED`. `-emit-plan`
does not hash, so only a run that builds or `-dry-run`s shows such a refusal.

## BUILD Validation

`--validate-build-files` must reject source that the discovery graph would
silently omit. In particular, every supplied Cargo-manifest directory must be
covered by a runnable `BUILD`, `BUILD_windows`, `BUILD_mac`, `BUILD_linux`, or
`BUILD_mac_and_linux` in that directory or an ancestor beneath `code/`. A file
containing only blanks or comments is not runnable and cannot be used as a
one-touch bypass. Generated and vendored directories use the exact artifact
skip registry defined by the language-neutral conformance contract.

Intentionally uncovered manifests are policy data in
`code/BUILD-EXEMPTIONS`. Each `EXCLUDED` or `PENDING` entry requires a portable
repository-relative path and a non-empty reason. Duplicate, unsafe,
out-of-scan, artifact, unknown-kind, and reasonless entries are errors. An
entry is also an error after its directory disappears, its Cargo manifest is
removed, or a runnable BUILD begins covering it. This makes PENDING debt
countable and prevents the ledger from silently outliving the gap.

Portable engines consume the closed `orphan_crate_coverage` snapshot in
[`build-tool-conformance.md`](build-tool-conformance.md#13-closed-pure-domain-fixture-model).
The neutral check receives normalized manifest, directory, BUILD-state, and
ledger records as inert data. It performs no filesystem walk, Git query,
process launch, environment lookup, or network access; native enumeration and
file reading stay outside the process-free oracle.

The generalized `orphan_package_root_coverage` contract is distinct from the
Cargo gate. It enumerates only direct `code/packages/<established-lane>/<name>`
roots, pins one compact source witness selected by the governed language-source
registry, and ignores virtual roots plus exact generated components from that
registry. Its closed snapshot is capped at 8,192 roots, 16,384 BUILD fronts,
8,192 exemptions, and 2,000,000 canonical compact-JSON UTF-8 bytes. It shares
the five exact BUILD names, component-wise ancestor coverage, ledger grammar,
stale-entry behavior, collision rules, and deterministic ordering above while
using package-root-specific unlisted and empty-front diagnostics. Native Go
discovery streams and bounds caller-selected filesystem data without invoking
Git or acquiring process, environment, or network authority. OCaml remains an
emerging lane until its promotion gates pass and is therefore not in this
fifteen-lane denominator.

After the closed snapshot passes all shape, entry-count, and byte-size checks,
the pure validator may index those in-snapshot BUILD fronts by their exact
slash-delimited parent directory. For each package root, runnable coverage and
empty-front diagnostics are resolved independently by walking from the root
directory toward `code/`, stopping at the nearest ancestor that has a front in
the requested state. Within one directory, choose the front with the earliest
rank in the five-name BUILD resolution order, then the lexical path. A nearer
front in the other state does not stop the search. The index is request-local
and must not change snapshot rows, diagnostics, byte-exact path matching, or
their ordering; it never reads or caches live filesystem state.

Haskell packages carry one platform-routing rule. GHC 9.4.8's macOS bindist
hardcodes a Command Line Tools SDK sysroot; when the runner's default developer
directory is an older Xcode beside newer Command Line Tools, that Xcode linker
cannot read the CLT SDK's `arm64e.x1` stubs and every link fails. Cabal builds
a package's whole local project in the one process the package root's BUILD
line starts, so fixing a dependency's BUILD never protects the root that
selected it. Every BUILD line a `haskell` package runs on macOS (the file
Darwin resolves: `BUILD_mac`, then `BUILD_mac_and_linux`, then `BUILD`) must
therefore select `DEVELOPER_DIR=/Library/Developer/CommandLineTools` behind a
`[ "$(uname -s)" = Darwin ]` check, in one of two accepted shapes:

```sh
# Prefix: export inside this line's own `sh -c`, then the unchanged command.
if [ "$(uname -s)" = Darwin ]; then export DEVELOPER_DIR=/Library/Developer/CommandLineTools; fi; cabal test all
# Inline: the assignment scoped to the Darwin branch's Cabal command.
if [ "$(uname -s)" = Darwin ]; then DEVELOPER_DIR=/Library/Developer/CommandLineTools cabal test all; else cabal test all; fi
```

Both scope the selection to that line's process tree (each line is its own
`sh -c`), leave other platforms' inherited environment untouched, never call
`xcode-select`, and keep the package command's exit status as the line's exit
status. A line consisting only of the `BUILD_TOOL_UNSUPPORTED` protocol record
or of a bare `echo` launches no toolchain and is exempt. Comment lines never
satisfy the rule. `--validate-build-files` rejects a missing selection and
names the file and the governing lesson
(`lessons.d/ghc-must-select-the-linker-matching-its-hardcoded-macos-sdk.md`).
This rule is implemented by the Go reference tool; it has no neutral
conformance fixture yet.

Tracked dependency artifacts are a separate validation boundary. The closed
`tracked_artifact_absence` snapshot supplies bounded path and entry-kind
records as inert data and declares the exact Unicode `17.0.0` data version.
Portable engines use that one version for NFC, NFKC, full default folding, and
root full uppercase rather than inheriting host-runtime tables. They normalize
separators, reject unsafe paths without echoing them, and reject every case or
Unicode compatibility alias of a `node_modules` path component. A separator
may not create an empty component at the end of a path: trailing slash and
backslash inputs fail with
`EMPTY_SEGMENT` after normalization. Regular files, symlinks, and reparse
records are classified identically and never opened or followed. Native Git
index enumeration and host-filesystem metadata collection stay outside the
language-neutral process-free oracle.

## Build Execution

### Change Detection

The primary change detection mode uses git:

```
git diff --no-renames --name-only -z <base>...HEAD --
```

The Go tool asks this question through the source-control port
(`go/source-control`, [KILN19](KILN19-source-control-port.md)), not by running
git itself: its composer (`main`) wires in the port's git adapter, which runs
`git diff --name-status -z --end-of-options <base>...HEAD --` under the
hardening of KILN19 §6.1, and `internal/gitdiff` sees only the port's
added/modified/deleted answer (#21781). Two consequences differ from the
other implementations: a shallow repository gets no answer (its cut history
can hide committed changes), and only a base that shares no history with
`HEAD` is compared tip to tip (`<base> HEAD`); any other failed diff is no
answer.

Every implementation MUST read paths as raw, NUL-delimited records (`-z`). Without it Git C-quotes any path holding non-ASCII bytes, `"`, `\` or a control character, the quoted text matches no package prefix, and the owning package is silently not selected. Paths are never trimmed or split on newlines. Rename detection MUST be off (`--no-renames`), so a rename lists both its old and its new path. A tool that needs each path's status uses `--name-status` in place of `--name-only`. The revisions MUST be closed with `--`, so that a committed file named like a revision cannot make Git refuse to answer.

The Perl tool's `GitExec` finds and starts git itself on both of its capture paths, the forked one and the Windows `IPC::Open3` one (#22382).

- **Lookup.** It searches only absolute `PATH` entries, for `git.exe` on Windows. The first entry holding a git decides.
- **Exec.** It execs the symlink-free file (`Cwd::abs_path`), which on Windows must be an `.exe`, by absolute path. No shell runs and no second `PATH` search happens.
- **Refusal.** It refuses a git that is, or lies under, the repository root. Each check looks at the file as found, the file resolved, and the found file's directory resolved. Each compares against the root both as given (made absolute) and resolved. Any one of three checks is enough:
  - the folded spelling as found (slashes unified, case ignored, whole components);
  - the same comparison on the resolved paths;
  - `stat` device and inode, compared at every directory above the program. A failed `stat` refuses. Where `stat` reports no inode numbers, this check abstains.

  It also walks the found path as the kernel resolves it, one name and one symlink hop at a time, and refuses if any directory a name is read from is inside the root.
- **Environment.** It replaces the whole environment with:
  - the hardening, except `GIT_ALLOW_PROTOCOL=none` (on Windows, Perl passes an empty value as no variable at all);
  - `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_PAGER=cat`;
  - `GIT_CEILING_DIRECTORIES` set to the resolved root's parent. A parent that holds `:` or `;` is refused.
  - `SYSTEMROOT`, on Windows.
- **Fallback.** Without a trustworthy git, every call is a failed result, and callers build more.

Git MUST NOT be able to run a program that the repository's own `.git/config` names. An earlier build step with write access to the checkout could plant one. Every git command an implementation runs therefore:

- prepends:
  - `--no-pager`;
  - `--work-tree=.`, run from the repository root, so `core.worktree` cannot move the work tree to a parent and turn every answer into an empty subdirectory answer;
  - `-c core.fsmonitor=false`;
  - `-c core.hooksPath=/dev/null`;
  - `-c diff.submodule=short`;
  - `-c core.alternateRefsCommand=`;
  - `-c credential.helper=`;
  - `-c core.askPass=`;
  - `-c core.commitGraph=false`, so a planted `.git/objects/info/commit-graph` cannot swap the tree or parents git uses for a commit (git takes them from the graph without checking its checksum, and a diff between two commits then lists fewer files);
  - `-c advice.graftFileDeprecated=false`, which silences the hint `GIT_GRAFT_FILE` would print on every call.

  Command-line settings outrank every configuration file and reach the child processes git starts.
- passes `--no-ext-diff --no-textconv --submodule=short --ignore-submodules=none --no-color --text --no-relative --inter-hunk-context=0` to every `diff`, including `-G` and patch-mode diffs. The first three stop `diff.external`, textconv drivers and a child diff inside a submodule. `--ignore-submodules=none` stops `.gitmodules` or `diff.ignoreSubmodules` hiding a changed submodule. `--no-color --text` stop `color.diff=always` or a `-diff`/binary attribute turning a patch into text with no `+`/`-` lines while git still exits 0. `--no-relative` stops `diff.relative` narrowing the change list. `--inter-hunk-context=0` stops `diff.interHunkContext` fusing nearby `ci.yml` hunks, which would turn the unchanged lines between them into context that vouches for a shared edit.
- runs with standard input closed and a timeout on patch diffs: a configuration include pointed at a FIFO otherwise blocks forever.
- sets `GIT_NO_REPLACE_OBJECTS=1` and `GIT_GRAFT_FILE=/dev/null`, so neither replace refs nor `.git/info/grafts` can rewrite what a diff sees or move the merge base past committed changes, and `GIT_TEST_COMMIT_GRAPH=0`, so an inherited value cannot turn the commit-graph back on;
- sets `GIT_NO_LAZY_FETCH=1` and an empty `GIT_ALLOW_PROTOCOL`, so git never fetches, not even over https. A fetch's destination (`remote.<name>.url`, `url.<base>.insteadOf`) and its https session (`http.*`: a cookie file it overwrites, a resolver and certificate check that send the operator's credentials elsewhere) are chosen by repository config. A partial clone (CI checks out with `blob:none`) therefore fetches the blobs the build tool's patch diffs read, `ci.yml` and BUILD fronts, in a workflow step before the build tool runs.

The user's own system and global configuration still apply, except to the Go tool, none of whose git commands reads either: they all run the environment the source-control adapter builds from nothing (KILN19 §6.1, #22197). These settings cover repository configuration and info files, not a `.git` directory rewritten outright: refs, `packed-refs`, loose objects (git does not re-hash an object it reads), pack `.idx` and `multi-pack-index` files (which map ids to pack offsets) and alternates can still make a diff say less. Turning off the commit-graph does not make the object store trustworthy. Against that, the guarantees that remain are that git starts no program and fetches nothing. A diff that git cannot complete, for example because a blob is missing, MUST NOT be read as "no change": the Go tool selects every toolchain when it cannot read the CI workflow's patch (git failed, timed out, or printed a file header with no hunk), and treats every changed BUILD front as ordinary when the `-G` pass fails. The Go tool's change list comes from the source-control port's git adapter, whose commands only `internal/gitrunner` starts and only `main` wires in (#21781); its other git commands (the `-G` pass, the CI-workflow patch, the `ls-files` validators) go through `internal/gitexec`, and tests forbid starting git anywhere else (#21793). `main` resolves git once for all of them and for the adapter (#22197): an absolute path with every symlink resolved, refused when the program, or any directory above it, is the repository root or lies inside it, compared by resolved path and by file identity rather than by spelling, and refused when either path cannot be resolved. It passes that program and the adapter's environment to `internal/gitexec` as a value, so no pass searches `PATH` again or inherits the build tool's environment (`GIT_DIR`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_CONFIG_*` and the like cannot redirect it); without a trustworthy git every pass fails closed. The other implementations are tracked in #21847.

An implementation MUST keep two outcomes apart: Git **answered with no paths** (an empty diff: the branch's tree equals its base) and Git **gave no usable answer** (it exited non-zero, or its output could not be decoded completely). An empty diff is a real answer and selects nothing ("nothing to build"). Only a failure may take the conservative fallback (the hash-based cache, or a `null` affected set in a plan), and a failure MUST be reported loudly, because on a fresh CI runner that fallback rebuilds every package. A change source that returns the same empty list for both, leaving the caller to test its length, turns every empty pull request into a full rebuild; the Go tool's `gitdiff.GetChangedFilesWithStatus` returns an `error` for this reason.

The Python tool's `gitexec` does the same (#22382): it looks git up only in absolute `PATH` entries (never the current directory, which `shutil.which` and Windows process start would search), only as `git.exe` on Windows, and runs the file with every symlink resolved (on Windows it too must be an `.exe`, named outright as the image to start). It refuses a git that is, or lies under, the repository root, by spelling (case ignored, whole components), by resolved path and by file identity (`os.stat`), and refuses when any of these cannot be answered. Each check looks at the file as found, the file resolved, and the found file's directory resolved, so a `PATH` alias outside the checkout that leads into it is caught too. It also walks the found path as the kernel resolves it, one name and one symlink hop at a time, and refuses if any directory a name is read from is inside the root, so a chain that passes through the repository part-way is refused even when it ends outside. Its environment is built from nothing: the hardening above, `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_PAGER=cat`, `GIT_CEILING_DIRECTORIES` set to the parent of the resolved root (refused when that parent holds `:` or `;`, where git would split it), and on Windows `SYSTEMROOT`, so a caller's `GIT_DIR`, `GIT_WORK_TREE` or `GIT_INDEX_FILE` cannot redirect a pass. Without a trustworthy git, every pass raises `FileNotFoundError`, and its callers build more.

This produces the list of files that changed relative to the base branch (typically `origin/main`). Changed files are mapped to packages by path prefix matching. The dependency graph is then used to find all affected packages — both directly changed packages and their transitive dependents. A package whose only changes are additions or edits of package-local metadata (its root changelog, capability manifest or assurance evidence; see below) is rebuilt without its dependents.

The Ruby tool's `GitExec` resolves and runs git the same way (#22382). It looks git up only in absolute `PATH` entries, and only as `git.exe` on Windows. It runs the resolved file through the `[program, argv0]` form, so there is no shell and no second `PATH` search. It refuses a git that is, or lies under, the repository root. Any of three checks refuses: the spelling (case ignored, whole components), the resolved path, or file identity (`File.identical?`, after a `File.stat` that must succeed). Each check looks at the file as found, the file resolved, and the found file's directory resolved, so a `PATH` alias outside the checkout that leads into it is caught too. It also walks the found path as the kernel resolves it, one name and one symlink hop at a time, and refuses if any directory a name is read from is inside the root. It also refuses when a step cannot be answered. It runs git with exactly the environment it builds (`unsetenv_others`):
- the hardening above;
- `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_PAGER=cat`;
- `GIT_CEILING_DIRECTORIES` set to the resolved root's parent, refused when that parent holds `:` or `;`;
- `SYSTEMROOT`, on Windows only.

Without a trustworthy git, every command returns a failed result, and its callers build more.

**Which trees count as "inside".** In the Go, Python, Ruby, Perl, Rust and TypeScript tools, "the repository root" in the refusals above means every enclosing work tree of the root, not the root alone (#22382). Starting at the root and going up to the file-system root, each directory that holds a `.git` entry (a directory, or the file a submodule or linked worktree has) is one; when none holds one, the root alone is. So when the root is a submodule, a nested worktree or a subdirectory given with `--root`, a git elsewhere in the enclosing checkout is refused too. The walk is done for the resolved root and for the root as given (made absolute). The spelling checks use both sets, and the identity checks use the resolved set. An entry that cannot be found (a dangling `.git` link) does not mark a tree. A checkout that sits inside another repository, such as a home directory kept under git, therefore refuses every git below that directory; the build then takes its fallback and builds more.

Identity uses the file system's own answer where the language offers one (device and inode; on Windows the volume serial and file index, in Go, Python, Ruby and TypeScript). Two tools cannot always ask on Windows. Stable Rust exposes no file identity there, so the Rust tool compares canonical paths. Older Windows Perls report no inode numbers, and on those the Perl tool's identity check abstains; newer ones, the Strawberry Perl on the Windows CI runner among them, report them, and the check runs. Where either tool lacks identity, an alias that canonical spelling does not undo, such as a `PATH` entry written as a UNC administrative share (`\\localhost\C$\...`) into a `C:\` checkout, is not recognised. Only the operator's own `PATH` can name such an alias; nothing in the checkout can create it.

On Windows the TypeScript tool also sets `PATH`, `HOMEDRIVE`, `HOMEPATH`, `LOGONSERVER`, `SYSTEMDRIVE`, `TEMP`, `USERDOMAIN`, `USERNAME`, `USERPROFILE` and `WINDIR` to empty, and `SYSTEMROOT` to the caller's value (empty when there is none). libuv copies any of these from the parent when the given environment lacks it, so leaving them out would not keep them out.

#### Repository input consumers

A few packages hold *repository-wide guards*: tests that walk the whole
`code/` tree rather than their own directory, so prefix matching never maps
their inputs to them. The Go tool keeps an explicit table of such consumers,
each with a predicate over raw Git paths. When a changed path matches, the
consumer is added to the affected set together with its prerequisites but
**not** its transitive dependents — only the data it reads changed, not its
code. Matching uses raw, uncleaned Git paths and never stats them (a deleted
input still selects), honors a single-language invocation, and fails the
plan if the consumer is missing from discovery.

| Consumer | Selected by |
|---|---|
| `rust/mosaic-package-resolver` | any `mosaic-package.toml`, `.mil`, `.mll`, or `.msl` under `code/` |
| `sites/products` | every listed `code/specs/` or `code/sites/` document referenced by product data or product prose |

The products document-input list is an exact list of files the renderer may
read. Its drift test must walk product records and prose, require each
referenced tracked document to select the products site, and retain negative
controls for paths the site does not read. Adding a product reference without
adding its source document to that list can leave rendered documentation stale.

#### Cargo dev-dependency test triggers

A Cargo `[dev-dependencies]` entry links a crate into another crate's tests,
never its library, so it is not a build-graph edge (the
`resolution/rust-field-aware` conformance case pins that, while pinning
build and target-specific dependencies as edges). It must still
re-run the dependent's tests: every Mosaic package and app is tested by a
Cargo smoke harness whose only in-repository dependencies are dev-dependencies
on the Mosaic compilers and artifact builder, so without this a change to a
`mosaic-emit-*` backend re-ran none of those suites.

The Go tool therefore keeps a second relation, *test triggers*: for each
package `D`, the packages whose `Cargo.toml` names `D` in a trigger table.
For languages `rust` and `wasm` the trigger tables are `[dev-dependencies]`
and every `[target.<cfg>.dev-dependencies]` (the union over all targets, since
CI runs on several hosts). For a `mosaic` package's harness (the `Cargo.toml`
beside `mosaic-package.toml`) they also include `[dependencies]` and
`[build-dependencies]` and their target forms, because a Mosaic package has no
Cargo graph edges at all. Every `[patch.<source>]` table is read for all three
languages, because Cargo builds the tests against a patched path even for a
registry dependency. The legacy `dev_dependencies`/`build_dependencies`
spellings are the same tables. Self-references are dropped. Change detection
applies the relation **one hop**:

```
closure  = AffectedNodes(changed)
closure ∪= triggers[a]  for every a in closure
affected = closure + prerequisites
```

A dev-dependent's own dependents are not added (its library is unchanged),
triggers are never chased transitively, and prerequisites are added after the
hop so they trigger nothing. Keeping the relation out of the graph is also
what keeps the graph acyclic: Cargo allows A to dev-depend on B while B
depends on A (the repository has such pairs), and as a graph edge that cycle
would fail every package's build.

For the full resolver, after the existing Mosaic-name collision check, strict
admission of selected Rust/WASM package trigger manifests happens before
normal graph expansion, language package-name probing, or traversal of other
trigger paths. The resolver captures each manifest once with the strict
reader's regular-file, opened-file identity, and size checks; package identity,
ordinary link edges, and test-trigger rows are derived from those same bytes.
A refused trigger manifest therefore cannot cause an earlier unguarded Cargo
name read. Selected roots are admitted in caller order, with no map iteration
choosing which refusal is returned. This order does not turn dev-dependencies
into build-graph edges or cause a closure-only dependency to follow its own
test triggers. The detailed snapshot, role, and error-order contract is in
`build-tool-conformance.md`.

Entries resolve **by path, not by name**: only entries with a `path` field
count. `filepath.Join(manifest directory, path)` has every symlink resolved
and is matched against the discovered packages' real directories, so neither
a crate declaring the same Cargo `name` nor a symlinked, differently-cased or
Unicode-normalization-aliased spelling of the path can move or drop the
trigger. The target is:

- a discovered package root: that package is a trigger. The chain does not
  end there. The build graph does record a Rust or WASM package's
  `[dependencies]`, `[build-dependencies]` and target forms, so when every
  link of that package resolves to another package, following it only
  re-derives what the one-hop rule already reaches through `AffectedNodes`.
  The graph cannot see the rest, though. It has no node for a crate that is
  not a package root (a nested or orphan crate, which may itself be reached
  only through a dev-dependency), so nothing such a crate links is a graph
  edge. It reads another language's package through that language's manifest,
  so a `Cargo.toml` at its root (a native extension) contributes no edge. And
  it resolves entries by Cargo name, where triggers resolve by path. Following
  every target keeps all three cases covered without depending on which of
  them applies;
- any other crate: if it lies inside a discovered package (another package,
  or the dependent itself), that package is a trigger, since prefix matching
  attributes changes there to it. If no package covers it, it must be listed
  exactly in `code/BUILD-EXEMPTIONS`. `engram-core-wasm` is such an orphan,
  and it is how `engram-app`'s tests reach `engram-core`;
- anything else (nothing there; an absolute or empty path; an uncovered crate
  that the ledger does not list, such as one under `vendor/` or outside
  `code/`) is an error.

In both of the first two cases the target's `[dependencies]` and
`[build-dependencies]` (target forms included, `[dev-dependencies]` not) are
linked into the dependent's tests too, so they are followed transitively with
the same strict reader. Each crate's closure is computed once per resolution
and cached, so the walk is linear in the number of crates (about 0.8 s for the
whole repository). A cycle among those tables is an error, as it is in Cargo,
so a cached closure can never be one a cycle cut short; cycles through
`[dev-dependencies]` (which the repository has) never arise, because
dev-dependencies are read only at the dependent. Chains deeper than 16 crates
are an error, not a truncation. Every repository manifest reached this way
must pass the strict reader. When this was added, `paint-vm-direct2d` (which is
reached) and `paint-vm-gdi` (which is not yet reached) were the only tracked
manifests it refused. Both declared `windows` as a `[dependencies.windows]`
sub-table, and both were rewritten as the equivalent inline table (the parsed
TOML is identical). The reader was not loosened.

Path entries resolve against every discovered package even when `-language`
filters the run, so a path into a filtered-out package is not mistaken for an
unlisted crate. A `.cargo/config` or `.cargo/config.toml` in the package
directory or any ancestor up to the repository root that sets `paths`,
`[patch]` or `[source]` (source replacement, which can serve a registry
dependency from repository files) is an error. Refusing is preferred to treating the file as a
rebuild-everything input, which would silently make every later change a
full rebuild. The repository's four configs only pick a Windows linker.
`[replace]` and `workspace = true` are refused, and so is a `git` source
that is not an `https://` or `ssh://` URL (a `file://` URL or bare path can
name a predictable checkout directory with no trigger).

The cost is deliberate. Measured on the repository when this was added, a
one-line change to `mosaic-emit-qt`, `mosaic-emit-flutter` or
`mosaic-package-artifact-builder` went from 73 selected packages to 158
(`moslayout-compiler`: 74 to 160): 27–28 Mosaic package and app suites,
`rust/venture-browser-qt`, `rust/venture-browser-macos` and
`rust/venture-browser-windows` (which dev-depend on the artifact builder, the
last two through target tables), and their build prerequisites from the normal
prerequisite expansion (about 51 for `venture-browser-qt` alone). Dev-dependents
keep that expansion like every other selected package. The fan-out was
reviewed and accepted at 151, before target tables were read; reading them
added the remaining 7. Following crates transitively (non-package crates,
then package roots too) leaves those numbers unchanged and makes a change to
`engram-core` select 27 packages instead of 14 (`engram-app` and its Mosaic
prerequisites).

The reader fails closed, because a dropped trigger silently skips a
dependent's tests. It reads a plain TOML subset and stops the plan on anything
outside it:

- a multi-line string (`"""` or `'''`) anywhere in the manifest, a one-line
  string left open, mismatched brackets, or a value still open at the end of
  the file;
- a header or key it cannot decode (any backslash, an empty segment, a stray
  bracket). Quoted segments are decoded, so `["dev-dependencies"]` *is* the
  table;
- a trigger table in any shape but `[name]` or `[target.<cfg>.name]`: a
  sub-table (`[dev-dependencies.x]`), an array of tables, or a key elsewhere
  that writes one (`dev-dependencies.x = ...`, `target = { ... }`);
- inside a trigger table, an entry that is not `bare-key = "version"` or a
  one-line inline table (only an array value may continue onto the next
  line). Every inline-table field key must be bare, exactly lowercase and
  unique (Cargo ignores `Package`, so it must not be read as a rename), with a
  one-line string, boolean or array-of-strings value; nested inline tables,
  trailing commas, escapes and `workspace = true` are refused;
- for a Rust or WASM package, a write into a graph-edge table
  (`[dependencies]`, `[build-dependencies]`, `[build_dependencies]` and their
  `[target.<cfg>.…]` forms) in a shape the lenient edge reader does not
  model. Accepted: `[D]` and `[target.<cfg>.D]` holding one-segment keys whose
  value is a one-line string or an inline table (which may continue onto
  later lines) whose fields are all `key = value` with one-segment keys; and
  `[D.<name>]` and `[target.<cfg>.D.<name>]` sub-tables holding one-segment
  keys with one-line values. Refused: dotted keys there or anywhere else that
  reach such a table (`a.path = ...` in `[build-dependencies]`,
  `build-dependencies.a.path = ...` at the root, `dependencies.a = ...` under
  `[target.<cfg>]`), inline tables that spell one
  (`build-dependencies = { ... }` under `[target.<cfg>]`, `target = { ... }`),
  deeper headers and arrays of tables (`[dependencies.a.features]`,
  `[[dependencies]]`), any other value (an array, a number), a value that
  spans lines in a sub-table, any backslash in such a table's values, and
  workspace inheritance (`a = { workspace = true }`, or a `workspace` key in
  a sub-table): Cargo takes that entry's path from the workspace root's
  `[workspace.dependencies]`, which the edge reader never opens;
- a manifest that is not a regular file or exceeds 1 MiB, or one entry
  continuing past 256 lines or 64 KiB. The file is opened once, and the open
  handle must be the very regular file the size check saw (`os.SameFile`),
  so a symlink swapped in between is refused rather than followed.

The regression test for these limits constructs its manifest before starting
the parser timer. Its strict one-second budget measures refusal of the
oversized continued entry, not temporary-directory creation or writing the
1 MiB fixture. Repository-backed resolver tests may reuse a discovered package
and graph snapshot only within the same checked-out repository root. The
cached snapshot is immutable: tests that vary platform-selected BUILD content
or otherwise mutate packages must work on deep copies, and discovery or
resolution errors must still fail the test. Hand-built temporary repository
fixtures remain isolated per test.

A leading UTF-8 byte-order mark is stripped, as TOML allows.

#### Package-local metadata

Some files in a package are checked by the package's own BUILD but cannot be
read by any of its dependents' builds or tests. Rebuilding every dependent
when one of them changes costs CI time and proves nothing: before this rule, a
pull request that only added `rust/bounded-json/required_capabilities.json`
and a `CHANGELOG.md` entry selected 556 packages, and one that touched 40
such files across leaf crates selected 42.

The Go tool calls these files *package-local metadata*. A changed path is
package-local metadata when it lies in a package whose source mode is package
prefix (a shell `BUILD`, or a Starlark `BUILD` that declares no `srcs`), Git
reports it as **added or modified** (`A` or `M` in
`git diff --no-renames --name-status`), and its package-relative path is
exactly one of:

| Package-relative path | Read by | Why no dependent can read it |
|---|---|---|
| `CHANGELOG.md` | repository changelog checks in `code/scripts`; packaging file lists (gemspec `files`, `.cabal` `extra-doc-files`, Perl `MANIFEST`, npm `files`) | the checks are scheduled by changed path, not by package; packaging needs the file only to *exist* when a dependent installs the package from its path, and an addition or edit cannot remove it |
| `CHANGELOG.d/<name>.md` (direct children only) | the same changelog checks, and the package's own doc-shard check (for example `typescript/script-ductus`'s BUILD checks only its own shards) | same |
| `required_capabilities.json` | the package's own analyzer, cage-drift and manifest tests; packaging file lists | the generated cage (`gen_capabilities.go`, `src/capabilities.rs`) is source, so regenerating it still propagates; no tool composes a dependency's manifest into a dependent's |
| `effect_certificate.json` | the package's own `ca-capability-analyzer --verify-cert` step | only `rust/ca-assurance-report`, `rust/ct-compare` and `rust/gf256` have one, and each verifies its own |
| `assurance_report.json` | the package's own `ca-assurance-report --check` step, and `code/scripts/assumption_catalogue.py` | the script is scheduled by path |
| `evidence/**` ending in `.json`, `.cnf` or `.drat` | the package's own warrant evidence steps | same; these are the only extensions under any `evidence/` today |

`README.md` is **not** on the list. A Python dependent's BUILD runs
`pip install -e ../<dep>`, and hatchling then reads the dependency's
`readme = "README.md"`: deleting `python/html-renderer/README.md` breaks
`python/programs/pipeline-visualizer`'s install. Packaging reads a README for
the dependent too, not only while building the package itself, so README
changes propagate as before.

**Deletions, renames and type changes always propagate.** Packaging that
lists a file (above) fails when the file is missing, in the dependent's build
as well as the owner's. So only `A` and `M` can be local; `D`, `T` (for
example a file replaced by a symlink) and any status the tool cannot read are
ordinary changes. Renames need no special case: with `--no-renames` a rename
is the deletion of its old path plus the addition of its new one, and the
deletion propagates. A path whose status is unknown propagates.

Matching is exact and case-sensitive, applies only at the package root, and
uses raw Git paths. It is closed by use as well as by name: `CHANGELOG.d/`
admits only direct `*.md` shards and `evidence/` only `.json`, `.cnf` and
`.drat` data, so a script, source file, nested shard or anything else placed
there is ordinary source. `README.md`, `docs/CHANGELOG.md`,
`sub/required_capabilities.json`, `x/evidence/y.json`, `changelog.md`,
`CHANGELOG.md.bak`, a *file* named `CHANGELOG.d` or `evidence`, and
`evidence.bindings` are ordinary source. Nested names matter:
`rust/html-lexer` reads `rust/html-parser/tests/fixtures/README.md`, and
`rust/warrant-grammar` and `rust/warrant-ir` read
`rust/gf256/evidence.bindings`.

The other half of "closed by use" is enforced by `-validate-build-files`
(`internal/validator/metadata_exec.go`), which runs in the detect job of
every pull request: no tracked BUILD front, shell/PowerShell/batch script,
Cargo `path`/`build` value, Rust `#[path]` or Rust `include!` under `code/`
may execute a metadata-class location (any `CHANGELOG.d/` or `evidence/`
descendant, or any `CHANGELOG.md`, `required_capabilities.json`,
`effect_certificate.json` or `assurance_report.json`). Reading those files as
data (`include_str!`, `--check assurance_report.json`) is allowed.

The Go validator may skip running the existing regular-expression patterns on
a source line only when that line contains none of the exact literal markers
owned by `metadataExecBasenames` and `metadataExecDirectories`. Those two maps
remain the sole source of marker names: the four basename markers and two
directory markers that `IsMetadataClassPath` already recognizes. The prefilter
may admit extra lines for pattern matching; it must not reject a line that
could yield a path accepted by `IsMetadataClassPath`. Comment handling,
patterns, match order, returned references, and diagnostics remain unchanged.
This is only a necessary-literal fast path for the existing tripwire, not a
broader parser or a security boundary.

That check is a best-effort tripwire for honest mistakes, not a security
boundary. It matches literal paths in a fixed set of syntactic forms, so
indirection gets past it: a variable (`F=evidence/x; sh $F`), a pipe or
redirect (`sh < evidence/x`), a wrapper (`bash -c`, `env`, `timeout`,
`make -f`, `go run`), `include!(concat!(env!(...), ...))`,
`#[cfg_attr(..., path = ...)]`, a `build.rs` that copies a metadata file, and
anything in `package.json` scripts, Makefiles or non-Rust sources. The type
restriction above is what removes the accidental case. What remains is a
deliberate two-step: a reviewed pull request (which propagates normally,
because the wiring itself is a source change) makes behaviour depend on an
allowed-type data file, and a later `A`/`M` edit of only that file is then
local. Review of the first step is the control. The fixed-point test-only
reader described below is a separately registered exception: it reads
metadata from a different package without making that package's ordinary
dependents inherit the files.

A further `-validate-build-files` check guards a toolchain declaration rather
than metadata (`internal/validator/negctl_python.go`): every `BUILD*` file
directly in a package directory discovered for any platform
(`DiscoverPackagesAllPlatforms`, outside plan mode, so a directory whose only
file is `BUILD_windows` is covered on a Linux runner) that contains
`warrant_negctl.py` (the shared negative-control checker; plain substring,
comments included) must declare `# needs-toolchain: python` for the platform it
serves. A flagged file whose name is not a build-file name (`BUILD.bak`) is
reported with rename-or-remove advice. Nested non-package BUILD files are not
checked, since the build tool never runs them. Files that cannot be read are
reported as findings (the check fails closed); only an absent package directory
is skipped. It moved here from a build-tool Go test, which a pull request
touching only package BUILD files never selects.

Other packages do read some of these files, but none of them is a dependent
of the file's owner, so dependency propagation never selected them:
`rust/required-capabilities-compiler` reads
`rust/weather-agent-e2e/required_capabilities.json` (it is declared in the
repository source-input boundary), `rust/ca-assurance-report`'s tests read
`rust/gf256`'s evidence and reports, `rust/ca-capability-analyzer`'s tests
read `rust/ct-compare`, and `typescript/human-language-data`'s tests read
the `CHANGELOG.d/` shards of `typescript/script-ductus` and
`typescript/programs/language-ladder`, both of which depend on it. Before
adding a cross-package read of one of these files from a dependent, take the
file off the list.

Two fixed-point verification consumers read data from another Rust package
without a Cargo dependency edge. `rust/ca-assurance-report`'s fixed-point
source-equivalence test constructs a sandbox by copying
`rust/fixed-point/src/`, `rust/fixed-point/evidence/`, `Cargo.toml`,
`effect_certificate.json`, `evidence.bindings`, and `assurance-profile.json`,
then reads `code/specs/fixed-point.warrant`. `rust/warrant-ir`'s fixed-point
proof integration test embeds that Warrant file, `rust/fixed-point/src/lib.rs`
and `evidence.bindings`, frames the complete `rust/fixed-point/src/` source
tree, and reads `rust/fixed-point/Cargo.toml` to validate the default library
target and `package.autolib`. Both run through Cargo, so their exact external inputs also
include the root and Rust-workspace Cargo target configs and the workspace
manifest and lockfile. These are test-only input registrations; they do not
create dependency edges from fixed-point to either verifier.

Each repository input registration has an explicit kind: `file` or `tree`.
A `file` registration MUST resolve to one regular file; a directory at that
path is an error and MUST NOT be reinterpreted as a tree. A `tree` registration
MUST resolve to a directory; a regular file at that path is an error. The
registered kind is trusted metadata, never inferred from the current
filesystem. Tree roots are the exact `src/` and `evidence/` directories named
above; no ancestor, sibling, suffix, or package-wide directory is implied.

A registered tree is recursive, not a snapshot of the filenames currently
present. Before walking, hashing MUST validate the root and each ancestor from
the repository root without following symlinks or reparse points, including
when the tree is empty. Traversal MUST use bounded paged directory reads and
charge each entry against its limit before retaining it. The cache key MUST
include all regular files below the exact registered root, sorted by canonical
repository-relative path and framed with a distinct tree domain, root path,
file count, file path, file kind, byte length, and exact bytes. The `src/`
scope is a conservative all-file superset of the Rust producer's `.rs` source
tree; the evidence scope mirrors the sandbox's copied files.

Each tree is bounded to depth 32, 100,000 total entries, 4,096 bytes per
canonical path, 32 MiB of retained canonical paths, 8 MiB per file, and
128 MiB of bytes actually read. A content reader MUST enforce the file and
aggregate limits while streaming, as well as checking initial sizes. It MUST
verify that each opened descriptor is the same file at the registered path
before and after reading, with stable size and modification time, and compare
a final bounded inventory with the initial file and directory identities.
Same-name replacement, growth, addition, removal, a symlink or reparse point,
a special file, or any unstable traversal MUST fail hashing closed. Adding,
removing, or changing a file changes the digest. The filesystem tree is the
source of the digest, so an untracked file inside a consumed tree participates
whenever the consumer is hashed; unrelated untracked files outside the exact
roots do not. In particular, the fixed-point package's own external input set
remains its six exact Warrant, corpus and Cargo files; these additional tree
inputs belong only to the two verifier consumers.

A package whose **only** changes are package-local metadata is selected
like a repository input consumer: it and its prerequisites, not its
dependents, and it fires no Cargo dev-dependency test trigger, because its
library did not change. The package itself still rebuilds, since its own
BUILD may check the file it changed. Any other change in the same package
makes it an ordinary changed package again:

```
closure  = AffectedNodes(ordinary changed packages)
closure ∪= triggers[a]  for every a in closure
affected = closure + prerequisites
         ∪ repository input consumers + their prerequisites
         ∪ metadata-only packages     + their prerequisites
```

Both sets are computed per platform from the same platform-filtered path
list. A metadata change next to an edit of `BUILD_windows` is local on every
platform when the front qualifies as a BUILD front below (a Rust shell package,
status `M`); otherwise the front is an ordinary change on Windows (where it is
the selected front) and filtered out elsewhere, and the package is selected
everywhere.

##### BUILD fronts

An in-place edit of a package's own BUILD front is package-local too, under
conditions much narrower than the metadata list. A changed path is a
*package-local BUILD front* only when all of these hold:

1. It is at the package root and its package-relative path is exactly one of
   `BUILD`, `BUILD_linux`, `BUILD_mac`, `BUILD_mac_and_linux` or
   `BUILD_windows` (case-sensitive, raw slash path; a backslash never matches).
2. It is the front the platform selects (the existing platform filter drops
   the others).
3. Git status is exactly `M`. `A` can create the package on a platform or
   shadow the generic `BUILD`; `D`, `T`, renames and unknown statuses likewise
   change which file is selected, so they propagate.
4. The package is a shell BUILD package. A Starlark BUILD declares `srcs` and
   dependencies and always propagates.
5. The package's language is in a closed gate that holds only `rust`
   (`pkgmeta.BuildFrontLocalFor`).
6. No veto applies: (V1) any front of the package contains
   `BUILD_TOOL_UNSUPPORTED:` at HEAD, or the diff of a changed front adds or
   removes such a line (`gitdiff.GetChangedFilesWithStatus` asks Git with
   `-G` and reports those paths with the pseudo-status `!`); (V2) the front
   cannot be read or is Starlark content; (V3) another package's BUILD names
   this package's directory on a line that runs a BUILD front
   (`(cd ../x && sh BUILD)`, `call BUILD_windows`).

Evidence for the gate (mechanisms by which a dependent could observe a
prerequisite's BUILD):

| # | Mechanism | Handling |
|---|---|---|
| P1 | 11 packages execute other packages' BUILD files (`bash BUILD`, `sh BUILD`, `call BUILD_windows`) | V3, computed by scanning every BUILD front, never a list; `-validate-build-files` refuses an invocation naming no package directory and any script that runs a BUILD front |
| P2 | Dependents consume state a prerequisite's BUILD run leaves behind (installed rocks, `dist/`, `node_modules`): `lua/lexer` relies on prerequisites having run `luarocks make --local`; `typescript/bitset` reads `../test-bootstrap/dist` | Language gate. Rust dependents (Rust, wasm and every cross-language wrapper) compile a Rust prerequisite from source in their own `cargo` invocation and read no BUILD output |
| P3 | A dependent of a package whose BUILD is `BUILD_TOOL_UNSUPPORTED:` is reported unsupported and not run | V1 |
| P4 | A new or deleted front changes which file a platform selects | status `M` only |
| P5 | Starlark BUILDs declare `srcs` and `deps` | shell BUILDs only |

To add a language to the gate: show that every kind of dependent of that
language's packages builds the prerequisite from source in its own BUILD and
reads nothing a prerequisite's BUILD run produces, list the sampled BUILDs, and
add a row to the table above. `wasm` and `go` are the obvious candidates and
are not yet admitted.

Residual risks, accepted: a dependent that relies on a toolchain only its
prerequisite declares with `# needs-toolchain:` is not re-run when that
declaration is removed (the edited package itself is always selected, so its own
declaration is honoured); and indirection in the directory name of a BUILD
invocation (a variable or glob) that the validator's pattern does not match. The
scheduled full builds are the backstop.

The rule does not apply to:

- strict-glob Starlark packages, which keep their declared-source semantics:
  a declared `CHANGELOG.md` propagates, an undeclared one selects nothing, and
  their BUILD fronts always propagate;
- packages seeded for an external fixture, forced packages, or a
  repository-boundary consumer of the file, which are ordinary changed
  packages;
- `-force`, and the hash-based fallback below, which stays conservative.

CI gates (`code/specs/ci-gate-registry.md`) see the narrower affected set. A
gate whose path patterns match the metadata file still fires; one that fired
only because a dependent of the owner was affected no longer does.

The rule is pinned by the `metadata_policy: "package_local"` variant of the
shared `diff_selection` contract (`code/specs/build-tool-conformance.md`,
section 4), which the corpus oracle and the Go tool replay. The contract
models changed paths, not Git statuses or platforms, so the deletion rule and
platform filtering are covered by the Go tool's own tests. Implementations
that do not offer the policy keep the original contract, in which every
package-prefix path propagates; that is conservative, never wrong.

### Cache Hash Preparation

The cache-based build path uses SHA256 hashing for package inputs and their
dependencies:

1. Seed hashing with the packages selected for execution. When the affected
   set is known (non-null), seed only packages in both the execution list and
   affected set. A known empty affected set therefore has no hash roots.
2. Add the transitive provider closure of those roots from the complete
   platform-specific dependency graph. This closure is not restricted by the
   language or shard execution filter: an unchanged cross-language provider
   still contributes to its consumer's dependency hash.
3. Hash each selected package's source files (sorted by path for determinism).
4. Compute a "deps hash" by collecting hashes of all transitive dependencies.
5. For an unknown, non-forced selection, compare against the cache file
   (`.build-cache.json`) and rebuild when the package hash or deps hash
   changed. For a known affected set, that selection decides what executes;
   hashes are recorded with the result. Forced builds ignore prior cache
   entries.

A nil affected set means selection is unavailable or the invocation is a
forced/full build; in either case all execution packages seed hashing. Cache
fallback compares hashes only when the invocation is not forced. Hash
preparation never removes packages from the executor's package list or
plan/report metadata. The executor records unaffected packages as skipped
before reading their package or dependency hashes.

### Parallel Execution

The dependency graph is partitioned into independent groups — sets of packages with no dependencies between them. Groups are executed sequentially (respecting dependency order), but packages within each group run in parallel.

```
Level 0:  logic-gates  (no dependencies)
Level 1:  arithmetic, clock  (depend on logic-gates)
Level 2:  cpu-simulator  (depends on arithmetic + clock)
```

Parallelism is bounded by a configurable job count (default: number of CPU cores).

### Failure Propagation

If a package fails to build, all packages that transitively depend on it are marked "dep-skipped" and not executed. This avoids wasting time on builds that will definitely fail.

### Per-Command Timeout

A BUILD line that never returns must not be able to consume a whole CI job.
In 2026 one `rust/lzw` line hung on Windows CI and the job sat idle for 4h47m
until GitHub's 300-minute step limit killed it; because each package's output
is buffered until the package finishes, the log never said which command hung.

The Go build tool therefore bounds every BUILD command (each line the executor
hands to `sh -c` / `cmd /C`) with a timeout:

- **Flag:** `-command-timeout <duration>` (Go duration syntax, e.g. `90m`).
  **Default `90m`.** `0` disables the timeout. Negative values are rejected.
- **Why 90m:** the Linux build step is limited to 150 minutes and the Windows
  step to 300. The slowest legitimate single package seen on CI takes about 19
  minutes, so 90 minutes never kills real work, while a hang is cut off with at
  least an hour of Linux budget (3.5 hours on Windows) left to print
  diagnostics.
- **Scope:** per command, not per package. The clock restarts for each line.
- **Process tree:** on timeout the whole tree is killed, not just the shell
  (Unix: the command runs in its own process group and `-pgid` is signalled;
  Windows: `taskkill /T /F /PID`). After the kill, waiting for the output pipes
  is itself bounded (a short `WaitDelay`), so a grandchild that escaped the
  kill and still holds stdout open cannot block the build.
- **Outcome:** the package is `failed` (never passed or skipped), with return
  code 124 (the GNU `timeout` convention). Its stderr ends with a line
  naming the package, the 1-based index and text of the command, the configured
  limit and the elapsed time. All output buffered so far is printed exactly as
  for any other failure, and dependants are dep-skipped as usual.
- **Interrupt:** SIGINT/SIGTERM cancel all running commands the same way (exit
  130, packages failed), since process groups no longer receive the terminal's
  Ctrl-C. A clean exit that leaves a pipe-holding descendant fails and the
  leftover group is killed.
- **Not supported:** per-package overrides. BUILD files have no metadata
  channel for execution settings today, so the limit is global.

The timeout is **OPTIONAL for every implementation other than Go**. It is not
part of the portable CLI grammar or any conformance fixture, and no other
implementation is required to add the flag.

## CLI Interface

The implementations intentionally share the same overall CLI shape, but they
are not perfectly feature-identical. The Go tool is the reference behavior used
in CI. The portable parser subset is the bounded long-form grammar in
[`build-tool-conformance.md`](build-tool-conformance.md#12-cli-and-reporting).
That subset is a process-free contract: it normalizes supplied tokens and
deterministic null/default sentinels without consulting the host. Native tools
may retain additional spellings, but portable conformance is measured only
against that closed grammar.

```
build-tool [flags]

Flags:
  -root <path>          Repository root (auto-detect from .git if omitted)
  -diff-base <ref>      Git ref to diff against (default: origin/main)
  -force                Rebuild everything regardless of cache
  -dry-run              Show what would build without executing
  -jobs <N>             Max parallel workers (default: CPU count)
  -language <lang>      Filter: implementation-dependent; Go supports python, ruby, go, rust, typescript, elixir, all
  -cache-file <path>    Path to cache file (default: .build-cache.json)
  -command-timeout <d>  Go only: per-BUILD-command timeout (default 90m, 0 disables)
```

The portable form uses `--root`, `--diff-base`, `--force`, `--dry-run`,
`--jobs`, `--language`, `--cache-file`, `--validate-build-files`,
`--no-validate-build-files`, `--detect-languages`, `--emit-plan`,
`--plan-file`, `--shard-count`, `--shard-index`, `--emit-shard-matrix`, and
`--clippy`. Reserved adapter flags and shell, environment, redirection,
command-substitution, and response-file syntax are data errors; parsers must
not expand or execute them.

## Implementations

| Status | Languages | Notes |
|---|---|---|
| Operational front doors | C#, Elixir, F#, Go, Haskell, Lua, Perl, Python, Ruby, Rust, Swift, TypeScript | Behavior and maturity vary; Go is the CI reference. |
| Missing established front doors | Dart, Java, Kotlin | Required for final parity. |
| Emerging/future | C, C++, OCaml | Graduation requires an explicit applicability decision and conformance. |

The exact implementation inventory and remediation order live in
`package-parity-roadmap.md`.

## Migration Note

The build system previously used DIRS files to route directory traversal. DIRS files are plain text files listing subdirectories to descend into. That mechanism has been replaced by recursive BUILD file discovery because DIRS files create merge conflicts when multiple contributors add packages in parallel. Any remaining DIRS files are legacy and ignored.
