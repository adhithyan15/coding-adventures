# Build Tool (Go)

The **primary build tool** for the coding-adventures monorepo. Compiled to a native binary for fast, dependency-free CI execution.

Repository-input fixture relations use the exact package identities emitted by
discovery. Names preserve the package directory basename: for example,
`code/packages/ruby/unix_history_simulator` is registered as
`ruby/unix_history_simulator`. The same identity is used for fixture selection
and for the package's fallback cache inputs.

Changes to the shared native Perl Windows helper or the Rust `perl-bridge`
manifest, build script and source directory also select Conduit, IRC Server
Native and Conduit Hello for all/Perl builds. These external inputs must still
run the real XS consumers when no Perl package file changed. Missing consumers
fail closed; other language filters and lookalike helper paths stay separate.
The native recipes explicitly request Rust, and their shared helper also enables
the Windows native-suite gate, including for helper-only edits.

Changes to the exact shared
`code/specs/fixtures/build-tool-v1/cases/discovery-duplicate-identity.json`
fixture schedule its direct Elixir, Go, Ruby, Rust, Swift, and TypeScript
build-tool readers on every platform. The relation is case- and path-exact,
honors explicit language selection, unions ordinary package changes, and keeps
normal prerequisite closure. Missing applicable readers fail before a plan is
written; nested, renamed-target, backslash, backup, and other lookalike paths
do not acquire the relation. A rename or deletion still schedules readers from
the changed old path.

Changes to the exact `code/specs/fixtures/starlark-opcode-provider-v1/cases.json`
path also schedule the committed `go/starlark-compiler` native conformance reader
on every platform for all/Go invocations. Nearby schema/docs paths and other
language filters do not acquire that relation. Missing required readers fail
before a plan is written; ordinary affected-package propagation is preserved.

The exact `code/specs/fixtures/compiler-ir-v1/cases.json` path similarly seeds
the real `go/compiler-ir` BF03 native reader for all/Go selections, including
deleted/renamed old paths. Normal dependency propagation selects its consumers.
Other language filters and nearby schema/docs/lookalike paths do not gain that
relation, and a missing Go reader fails before plan output is replaced.

Changes to the exact `code/specs/gfm-fenced-block-v1/cases.json` or
`code/specs/fixtures/gfm-extension-v1/cases.json` path seed the TypeScript
`gfm-parser` native readers for all/TypeScript selections on all three
platforms, including deleted or renamed old paths. Normal dependency
propagation schedules their consumers. Nearby files and unrelated language
filters do not gain this relation; an absent or wrong-language reader fails
before plan output is created or replaced.

## What it does

This tool discovers packages in the monorepo by recursively walking for `BUILD` files, resolves inter-package dependencies, hashes source files for change detection, and only rebuilds packages whose source or dependency inputs changed. Independent packages are built in parallel using Go goroutines.

Changes to the exact shared language-registry discovery fixture schedule all
eleven native build-tool consumers, including Haskell, on every platform; a
source-reference check guards the selector map against new direct adopters.

Changes to the flat shared `graph-*.json` and `diff-selection-*.json`
conformance cases also schedule their thirteen direct native readers on each
platform. This fixture-only CI selection is bounded by the active language
filter, fails if an applicable reader root is missing, and does not force a
full build. Java, Kotlin, Dart, and OCaml readers are process-free domain
cores; the selection does not imply full build-tool adapter parity.

Changes to a flat shared `resolution-*.json` case schedule only its checked
direct native readers. The twenty-six cases have different reader subsets
across Go, Haskell, Lua, Perl, Python, Ruby, Rust, Swift, and TypeScript;
new cases must be classified before CI can plan them. This selection remains
unforced, honors the language filter, and fails if an applicable native root
is missing. The [CI-gate registry](../../../specs/ci-gate-registry.md)
contains the exact case-to-reader relation.

Changes to one of the eleven flat shared `hashing-cache-*.json` cases
schedule its direct native test readers without forcing all build tools.
C#, F#, and Lua read every case; Python reads missing, hit, and corrupt;
Go, Perl, and Swift read missing; Ruby reads missing plus the three dependency
adversarial cases; TypeScript reads corrupt. Newly added flat cases require
explicit classification before planning. The selector
keeps ordinary changed packages, works on all three platform plans and
single-language runs, and fails if an applicable reader root is missing.
Some native tests assert only digest slices; this scheduling rule does not
claim they replay the full neutral cache-decision oracle.

Changes to a flat shared `validation-*.json` case schedule only its direct
native validator readers alongside the neutral fixture gate. Nine checked
orphan-crate/tracked-artifact cases have eleven non-Go readers, five
package-root/Lua-Windows-sibling cases have a Go reader, and eight cases are
neutral-only. All twenty-two case names are classified explicitly: a newly
added flat case fails before planning until its reader relation is reviewed.
Raw-path matching excludes nested, backslash, case-varied, and backup
lookalikes; renamed/deleted source paths, ordinary package edits, three
platforms, and single-language plans retain exact selection. The
[CI-gate registry](../../../specs/ci-gate-registry.md) pins the relation.

Changes to a flat shared `plan-*.json` case similarly schedule only its
direct native reader. Python reads `replace-existing`, TypeScript reads
`portable-package-path`, and the other three checked cases are neutral-only.
An unclassified flat case fails before planning; exact raw-path matching,
language filters, and missing-root checks keep the affected plan bounded.
The change detector uses NUL-delimited Git paths, preserving non-ASCII names
without quote-path escaping before fixture classification.
The [CI-gate registry](../../../specs/ci-gate-registry.md) pins this relation.

## Rust fixed-point cache inputs

The `rust/fixed-point` package adds an exact repository-input relation for its Q16.16 Warrant model and named cases. The same six paths are used for change selection and package hashing: the root and Rust-workspace Cargo target configs, the workspace `Cargo.toml` and `Cargo.lock`, `code/specs/fixed-point.warrant`, and `code/specs/fixtures/fixed-point-q16-v1/cases.json`. Shared Cargo metadata also selects the existing Rust game-clock consumer and the two test-only fixed-point verifier consumers, `rust/ca-assurance-report` and `rust/warrant-ir`.

The report verifier reads the fixed-point `src/` and `evidence/` trees, package `Cargo.toml`, `effect_certificate.json`, `evidence.bindings`, `assurance-profile.json`, the Warrant spec, and the existing Warrant lane inputs. The WIR proof test reads the `src/` tree, `evidence.bindings`, Warrant spec, and package `Cargo.toml` to validate the default library target and `package.autolib`. Both hash the exact Rust workspace target configs, manifest and lockfile because their BUILD recipes invoke Cargo. These readers are registered as raw data inputs; they do not create Cargo graph edges back to fixed-point. The assurance reporter also compiles `code/specs/data/weakness-registry-v1.json` through the `WeaknessRegistry::embedded()` include. That exact path selects and hashes only `rust/ca-assurance-report`; at runtime the CLI tries the repository file first and falls back to the embedded snapshot. Renaming or deleting the compiled path still selects the package, and hashing fails closed when the declared file is absent. The Kiln export publishes the same exact relation.

An exact registered directory is recursively hashed with a tree-specific domain, sorted repository paths, file-kind markers, lengths and raw bytes. File and tree kinds come from the trusted registration; changing a registered root from one kind to the other fails closed. Additions, removals and same-length edits change persisted cache identity, including new untracked files inside a consumed tree; untracked files outside registered roots remain excluded. The traversal rejects linked ancestors, links and special files, reads directory entries in bounded pages, and enforces depth, entry, per-file and cumulative actual-byte limits. It checks opened-file and final-path identities so a replacement or mutation during hashing cannot be cached. The build-tool tests these consumers with isolated repository copies, cache hit/miss/restore probes, and Rust-filtered plan emit/replay.

## Portable source hashing

Extension and declared-source collection share the language-neutral v1 rules.
The Go implementation embeds a generated, strictly decoded projection of the
complete checked 23-language source-input registry. Production code never
reads the neutral fixture at runtime. Its seven role families distinguish
recursive sources and metadata, root-only exact and variable manifests, fixed
relative inputs, path-scoped companions, and exact package resources. Both
modes also include the five exact BUILD fronts and the universal root-only
`required_capabilities.json` input.

Unknown language keys fail before the package root is inspected. Exact package
inputs bind to their complete canonical `code/packages/<language>/<package>` or
`code/programs/<language>/<package>` root, so the Engram WASM resources cannot
widen to a sibling Rust package. The only nonstandard roots are the exact
registered `code/sites/blog` and `code/sites/landing-page` TypeScript profiles;
they are derived only from exact paths relative to the nearest real Git
repository root, so arbitrary, nested, and outside site roots fail before
traversal. Their eight and five authored
inputs are exact paths, so Markdown, identity JSON, image, and root CSS suffixes
do not widen to other packages. The exact case-sensitive 27-component
generated-directory registry is applied before every selector while preserving
near names such as `_Build`, `Blib`, `blib-example`, and `_build-example`; symlink and Windows
reparse-point components are never traversed.

Regenerate the embedded projection deterministically from the repository root:

```powershell
pwsh code/programs/go/build-tool/tools/generate-language-source-input-registry.ps1
```

The generator requires PowerShell Core (`pwsh`); Windows PowerShell 5.1 is not
supported because it does not provide the strict JSON APIs used to reject
duplicate keys before generation.

Package digests use hashing v1. Included files sort by normalized
repository-relative forward-slash UTF-8 path. Each path and its exact raw file
bytes are framed with unsigned 64-bit big-endian byte lengths before one
SHA-256 digest is computed. Absolute checkout paths, host locale, timestamps,
ownership, and directory enumeration order do not enter the digest, while a
same-content rename does. Stable lexical link/reparse checks run before and
after streaming and source identity/length is rechecked through the open file;
this is deliberately not described as an atomic descriptor-relative TOCTOU
boundary on every supported host.

Unreadable, unstable, non-portable, linked, or reparse-backed source inputs do
not produce a cache digest. `HashPackage` returns a checked error, and the CLI
emits the root-redacted `Error: HASH_PACKAGE_FAILED "<package-identity>"`
record with Go-escaped control characters and exits `2` instead of caching a
sentinel digest or printing an uncontrolled stack trace. Executor regressions
exercise hostile FIFO manifests on POSIX hosts; Windows builds use a
build-tagged helper and explicitly skip only that unavailable POSIX primitive.

When change detection provides a known affected set, cache hashing starts from
only those selected execution packages and includes their complete transitive
provider closure, including providers in other languages. This limits source
reads without changing the package list reported to the executor. A missing
affected set and forced builds keep hashing the full execution set.

## Process-free graph and diff selection

`internal/graphdiff` is the typed, host-authority-free core for graph planning
and diff selection. It consumes only caller-supplied immutable package, edge,
path, glob, and repository-boundary values; it does not read a checkout, invoke
Git, inspect the environment, launch a process, or use the network. The core
returns canonical prerequisite-first levels, exact dependent and prerequisite
closures, and stable empty-output diagnostics for graph cycles, unknown paths,
and match-work exhaustion.

The package-local suite dynamically enumerates the exact eight graph and twelve
diff-selection cases in the language-neutral v1 corpus. It covers the five
recursive BUILD fronts, strict character classes, repository-boundary reverse
selection and digest verification, both unknown-path policies, and the fixed
50,000,000-unit Unicode-scalar preflight. Structural and boundary validation
complete before the preflight; the preflight completes before any glob call or
unknown-path decision. This module is a native domain core and does not claim a
neutral adapter or any additional execution authority.

## Bounded CI gate selection

CI-gate evaluation remains process-free after the registry and change
snapshots are loaded. For ordinary pull-request snapshots, the evaluator first
extracts the literal leading and trailing path segments around each distinct
glob's wildcard region. Every distinct pattern/file pair pays for that bounded
segment filter; only pairs whose literal bounds can match pay the full
`(pattern scalars + 1) * (path scalars + 1)` matcher-grid cost. The combined
operation has a fixed 50,000,000 Unicode-scalar work-unit ceiling and completes
before package intersection or the first glob call. Exactly the ceiling is
accepted. A larger or overflowing operation returns
`CI_GATE_MATCH_LIMIT_EXCEEDED`; the front door exits before writing a build
plan or any partial gate outputs. Force, missing snapshots, and recognized
gating-machinery changes retain their all-gates-true bypass.

The native loader applies the neutral registry bounds first: at most 128 gates,
4,096 unique package names and path globs per gate, 512 Unicode scalars per
portable NFC glob, and collision-free gate outputs. Invalid registries and
globs therefore fail before a run-all bypass or ceiling result can hide them.

The shared globstar matcher memoizes each `(pattern index, path index)` state
for one call, including failed states. Its `**` recurrence consumes either zero
segments or one segment, which bounds recursive near misses by the dynamic-
programming state grid without retaining attacker-shaped data across calls.
Within a segment it implements the neutral Python `fnmatchcase` class grammar,
including leading-`!` negation, literal `^`, leading `]`, leading/trailing
hyphens, ascending ranges, and unmatched `[` literals.

## Building

```bash
cd code/programs/go/build-tool
go build -o build-tool .
```

On Windows, build the executable with the `.exe` suffix so PowerShell runs it
directly instead of asking which application should open an extensionless file:

```powershell
cd code\programs\go\build-tool
go build -o ..\..\..\..\build-tool.exe .
```

This produces a single static binary with no runtime dependencies.

## Usage

```bash
# Auto-detect repo root, build all changed packages
./build-tool

# Specify root explicitly
./build-tool -root /path/to/repo

# Rebuild everything regardless of cache
./build-tool -force

# Show what would build without actually building
./build-tool -dry-run

# Limit parallel workers
./build-tool -jobs 4

# Only build Python packages
./build-tool -language python

# Custom git diff base
./build-tool -diff-base origin/develop

# Custom cache file location
./build-tool -cache-file /tmp/my-cache.json

# Print captured output after the report when this exact package builds
./build-tool -show-success-output go/programs/build-tool
```

On Windows, use the compiled `.exe`:

```powershell
.\build-tool.exe -root . -diff-base origin/main
.\build-tool.exe -root . -validate-build-files -detect-languages -emit-plan build-plan.json
```

## CLI flags

| Flag | Default | Description |
|------|---------|-------------|
| `-root` | auto-detect | Repo root directory (walks up looking for .git) |
| `-force` | false | Rebuild everything regardless of cache |
| `-dry-run` | false | Show what would build without executing |
| `-jobs` | NumCPU | Maximum parallel build jobs |
| `-language` | all | Filter to any canonical discovery bucket, or `all` |
| `-plan-closed-language` | (none) | Only with `-emit-plan`: emit just the packages of this language whose transitive prerequisites are all of this language (a package with a foreign prerequisite is left out, not pulled in; `all` is refused). `-language` keeps its meaning; see `plan_language.go` |
| `-diff-base` | origin/main | Git ref to diff against for change detection |
| `-cache-file` | .build-cache.json | Path to the build cache file |
| `-validate-build-files` | true | Validate BUILD dependency metadata, established-lane package-root coverage, crate coverage, tracked artifacts, BUILD-front invocations, and negative-control checker users declaring Python |
| `-ci-gates` | code/specs/data/ci-gates.json | CI gate registry used to decide which Actions jobs this change needs; empty disables gating |
| `-shard-count` | 0 | Split an emitted plan (`-emit-plan`) into this many prerequisite-closed CI shards |
| `-shard-weights` | (none) | Measured per-package seconds (`ci-package-durations-v1`); selects locality-aware sharding v2 (see below) |
| `-shard-index` | -1 | With `-plan-file`, run only that shard |
| `-adaptive-pr-sharding` | false | With `-emit-plan`, opt into evidence-bounded incremental Linux and Windows PR shards |
| `-pr-shard-worker` | false | Require the persisted PR shard plan for this OS (`pr_shards` on Linux, `windows_pr_shards` on Windows; rejected on macOS) and `-shard-index`; no discovery fallback |
| `-prune-leaf-targets` | false | Delete a leaf package's own Cargo `target/` once it has built (CI disk budget) |
| `-emit-kiln-graph` | (none) | Write the `kiln-legacy-graph/1` export (KILN03 section 2) to this path and exit: every package, all three OSes, implies `-force` and `-language all`. Go-only; the other ports do not implement it |
| `-emit-kiln-steps` | (none) | Only with `-emit-kiln-graph`: also write the `kiln-legacy-steps/1` export (per package, the lines `executor.EffectiveStepLines` returns for this OS) from the same discovery pass; KILN04 section 4.8 |
| `-exec-wrapper` | (none) | JSON array of strings: a prefix for every BUILD step, run as `wrapper... sh -c <line>`. The wrapper (not the BUILD) gets `KILN_ACTION`, `KILN_STEP`, `KILN_STEP_COUNT`. Incompatible with `-clippy` and `-prune-leaf-targets` |
| `-command-timeout` | `90m` | Kill any single BUILD command that runs longer than this (Go duration such as `45m`; `0` disables; negative is an error). See [Command timeout](#command-timeout) |
| `-emit-results` | (none) | After the run, write the `kiln-legacy-results/1` record (status and step counts per package) to this path |
| `-show-success-output` | (none) | Print captured stdout and stderr for one exact package after the report, only when it built successfully |

### Package output on GitHub Actions

Failed-package output, the report's package table and `-show-success-output`
sections are chosen by packages, so on GitHub Actions each is printed between
`::stop-commands::<token>` and `::<token>::`, with a fresh random token per
block. The runner prints what is inside and obeys none of it. The tool's own
`::error` annotations come after the closing line. If no token can be had that
is absent from the text, the block is replaced by a plain-text notice.

Everything else the tool prints from a package, the repository, git or Starlark
is covered too. The runner obeys `::command::` at the start of a line and
`##[command]` anywhere in one:

- **Single values** (names in the progress bar, one-line errors and warnings)
  go through `logtext.Inert`, which prints CR and LF as `\r` and `\n`, `::`
  as `:\:` and `##[` as `##\[`. These escapes are visible so a reader can tell
  the log differs from the real name.
- **Multi-line diagnostics** (validator errors, git's standard error) keep
  their layout inside a `stop-commands` block (`reporter.LogGuard.Block`).
- **A Starlark BUILD with a syntax error** fails its package with
  `STARLARK_EVAL_FAILED` and is never run as shell. A run or dry run that
  selects it exits 1, and no plan or export that would run it is written.
- **A Starlark BUILD that declares no target** fails its package with
  `STARLARK_NO_TARGETS`, in the same way. Assign the rule calls, as in
  `_targets = [py_library(...)]`: a rule returns its target and does not
  register it.
- **A Starlark runtime or limit error**, or any error in a loaded file, stops
  the run with exit code 2 and an escaped message. BUILD files are given `_ctx`
  (spec 15), and `load()` labels may not leave the repository.

**Not covered: problem matchers.** `setup-go`, `setup-node`, `setup-dotnet`
and other setup steps register patterns that scan every line, quoted or not, so
a package can still raise a file annotation. The tool deliberately does not
emit `::remove-matcher`: the change would last for the rest of the job and also
drop the annotations for real compile errors, and the list of owners belongs to
third-party actions, so it would silently fall behind as they change. A matcher
cannot mask, mute or set outputs (#22687).

### Command timeout

Every BUILD command runs under a timer (`-command-timeout`, default 90 minutes,
`0` to disable). A command that outlives it has its whole process tree killed
(a process group on Unix, `taskkill /T /F` on Windows), the wait for its output
pipes is bounded so a leftover grandchild cannot hold the build, and the package
FAILS with return code 124. The package's output ends with a line like:

```
rust/lzw: command 2 of 3 `cargo test` timed out after 1h30m0s (limit 1h30m0s); killed its process tree
```

All output buffered before the hang is printed as for any failure. The clock is
per command (it restarts for each BUILD line), and there are no per-package
overrides. The default exists because a single hung Windows command once idled a
CI job for 4h47m, with no log of which command it was. Because each command runs in its own process group, Ctrl-C (SIGINT) and SIGTERM
are caught by the tool and kill every running command's tree; the run then
exits 130 and reports it was interrupted. A command that exits cleanly but
leaves a background process holding its output fails, and that leftover group
is killed. On Windows the tree kill needs `taskkill`; if it is missing from
PATH the tool falls back to killing only the shell, so descendants may linger
(the wait for their pipes is still bounded). See
`code/specs/12-build-system.md`, "Per-Command Timeout".

### .NET coverage not collected

A .NET package can fail coverlet's threshold with every test passing because
vstest killed the test host before coverlet.msbuild wrote its hits file at
exit. Every module then reads 0%. When a FAILED package's last coverlet
module table reads 0% line and 0% method in every row (or coverlet logged
`Hits file … not found`), the report prints a `COVERAGE NOT COLLECTED: …`
line under its `--- FAILED:` header. Under GitHub Actions it also writes an
`::error title=.NET coverage not collected::` annotation. This is a diagnosis
only: the package still fails. CI raises `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT`
to make the race rare; see
`lessons.d/coverlet-msbuild-flushes-hits-at-process-exit-and-vstest-s-shutdown-timeout.md`.

### Kiln legacy graph export

`-emit-kiln-graph out.json` hands the repository's language knowledge to Kiln
as plain data, so Kiln's core never has to parse a manifest. For every
package (including ones that only have a BUILD file for another OS) it lists
the selected BUILD file per OS (or `null`), direct dependencies per OS,
`dev_deps` (the Cargo test-trigger relation, inverted), `repo_inputs` (every
external input the change selector uses: the repository-input consumer table,
the native fixture readers, the external corpora and the CV02 spec; built in
`external_inputs.go` from the selector's own tables so they cannot drift) and `extra_toolchains`.
Lists are sorted and de-duplicated, so output is byte-identical for a tree.
See `kiln_graph.go` for the field-by-field contract and
`testdata/kiln-legacy-graph.golden.json` for the pinned format. `repo_input_globs`
holds pattern-valued inputs (`**` any depth, `*` within a segment), e.g. the
Mosaic guard's `code/**/?*.mll`; `repo_inputs_unknown` is set only for a
consumer that declares neither (none today).

The CLI fails closed: it exits non-zero if no packages are found, if a
selector relation names a package discovery did not find, if a package path
cannot be made repo-relative, or if the output path is a symlink. The file is
written atomically (temp file, fsync, rename).

The package-root BUILD-front lookup is indexed once per validated snapshot
instead of rescanning and sorting all fronts for each orphan root. On a
Linux/amd64 repository checkout, a same-worktree Go 1.26.1
control-to-candidate pair measured graph-plus-steps export at 32.873s to
30.386s and the three-shard all-language plan at 33.516s to 29.001s. All three
export files were byte-identical. These are local metadata-export phase times;
they exclude a cold compiler build and do not predict hosted CI wall time.

### Kiln tracing hooks

Kiln traces legacy BUILD steps (KILN04 section 4.3) by running this tool with
two flags.

`-exec-wrapper '["kiln","sandbox-exec","--"]'` puts the wrapper argv in front
of every step: `kiln sandbox-exec -- sh -c <line>` (`cmd /C <line>` on
Windows). The value is a JSON array of non-empty strings; anything else is a
usage error, as is combining it with `-clippy` or `-prune-leaf-targets`
(recording needs both off). The BUILD line is passed through unchanged. The
wrapper process receives `KILN_ACTION` (package path relative to the repo
root), `KILN_STEP` (0-based) and `KILN_STEP_COUNT`; these are for the
wrapper, which must scrub them before the step runs, and a BUILD must never
read them. Without the flag nothing changes.

`-emit-results out.json` writes, atomically (temp file, fsync, rename; a
symlink path is refused), after the run and even if a package failed:

```json
{"schema":"kiln-legacy-results/1","packages":[{"package":"code/packages/go/demo","status":"built","steps_run":3,"steps_total":3}]}
```

`status` is the executor's own status (`built`, `failed`, `skipped`,
`dep-skipped`, `unsupported`, `dep-unsupported`, `would-build`). `steps_run`
counts steps started, so a failure in step 2 of 3 reports 2 of 3; a package
that never ran reports 0 of its BUILD's step count. Packages are sorted by
path. It works with or without `-exec-wrapper`.

### Sharding v1 and v2

Main CI splits its forced full build across 15 runners. Each shard must be
*prerequisite-closed* -- it builds everything its packages depend on -- so
any prerequisite two shards share is built twice. Sharding v1 deals packages
round the shards by a heuristic cost ("a Rust crate costs 6") and only then
copies each one's prerequisites in, which on the real repo multiplied the
work by 2.8x. Sharding v2 (`-shard-weights`) hands out whole dependency
closures, biggest first, to the shard that gains the least *new* work while
staying within a fair share, and costs packages in measured seconds:

| 2026-10-18 main plan, 15 shards | package builds | heaviest shard | lightest shard |
|---|---:|---:|---:|
| v1 | 14,878 | 233 min | 134 min |
| v2 | 5,908 | 69 min | 69 min |

Refresh the durations from finished main runs with
`python3 code/scripts/ci_package_durations.py --runs <run ids>`. A package
the file has not seen yet costs its toolchain's median, so a new package
never needs a refresh to be scheduled sensibly. See
`internal/plan/shard_weights.go` for the algorithm and
`code/specs/build-plan-sharding.md` for the contract.

For pull requests only, detect may opt into the Linux adaptive pilot. It keeps
small or unmeasured plans on the existing one-runner path and adds at most three
Linux workers only when the weighted estimate proves at least a 20% longest-shard
reduction without more than 30% duplicate serial work.

The same flag plans the Windows PR leg separately, from the Windows platform
state (`platform_overrides.windows`), with the same thresholds and up to three
Windows workers. The durations file is measured on Linux, so Windows reads it
times 1.3, the Windows/Linux ratio of two daily cross-OS full builds; uniform
scaling never moves a package between shards, it only shifts the 1,800-second
floor. A selected Windows split is written as `windows_pr_sharding_selected`
and `windows_pr_shards` and published as `windows_pr_sharded=true`. A pull
request never gets a macOS leg; macOS is covered by the daily cross-OS full
build.

For strict Starlark packages with declared sources, diff selection recognizes
only the exact recursive build fronts `BUILD`, `BUILD_windows`, `BUILD_mac`,
`BUILD_linux`, and `BUILD_mac_and_linux`. Near names such as `BUILD_debug` and
`BUILD.bak` are known in-package paths but do not select the package unless a
declared source glob matches.

The validation checks read only regular files that resolve inside the
repository, up to a size cap, and fail on any file they refuse.

`-validate-build-files` also fails closed when Git tracks any `node_modules`
path. Dependency directories are machine-local build products; committing one
can hide an absolute symlink that works only in its author's checkout.

The same gate streams direct roots under each of the fifteen established
`code/packages/<language>/` lanes. A root is eligible only when the governed
language-source registry supplies a compact source witness; exact generated
components and reviewed virtual roots stay excluded. A runnable one of the
five canonical BUILD fronts in the root or a component-wise ancestor covers
it. Remaining reviewed gaps must carry a reasoned `EXCLUDED` or `PENDING`
entry in `code/BUILD-EXEMPTIONS`, and stale entries fail the gate. Discovery is
bounded before retention and never shells out to Git.

## Deciding which CI jobs to run

Emitting a plan also decides which GitHub Actions jobs the change needs. The
tool reads the registry named by `-ci-gates`, intersects each gate's declared
packages with the affected closure and its declared path globs with the raw
changed-file list, then writes the verdicts into the plan as `ci_jobs` and emits
`run_<gate>=true|false` to stdout and `$GITHUB_OUTPUT`. `ci.yml` uses those as
job-level `if:` conditions.

Evaluation fails open. Force mode, an unavailable git diff, or a change to
`ci.yml` or the registry itself runs every gate; main-branch pushes already pass
`-force`. A gate declaring neither packages nor paths is rejected at load time,
because a gate that can never fire looks exactly like one that always passes.
The package-local suite also consumes every process-free
`ci-gate-selection-*.json` fixture from the shared build-tool v1 corpus, which
is the portable oracle for other implementation lanes.

Every gate needs both clauses. Files under `code/specs`, `code/fixtures`,
`code/grammars`, and `code/scripts` map to no package at all, so the path clause
is the only thing that can see a fixture or grammar edit. See
`code/specs/ci-gate-registry.md`.

The `build-windows-os-suites` step gate includes `rust/programs/closurec`
and its CV02 acceptance specification. Rust toolchain selection alone does not
run ordinary Windows package tests; this gate makes the compiler's native
publication/ACL regressions execute for compiler or affected dependency changes.
The exact CV02 specification path also selects `rust/programs/closurec` on all
three platforms and requires Rust, including specification-only diffs. Planning
fails if that consumer is missing; explicit non-Rust language filters skip it.
Emitted-plan regressions check the actual test command, affected compiler,
toolchain and Windows gate together without forcing unrelated packages.
Acceptance still requires a non-skipped test step and successful package result.

The shared `discovery/language-registry` case needs an additional, bounded
package-selection rule: changing its exact JSON file schedules each native
build-tool test consumer (the two .NET fronts plus Elixir, Go, Haskell, Lua,
Perl, Python, Ruby, Rust, Swift, and TypeScript) in the ordinary affected build plan. The rule
unites those roots with other changed packages on every platform; it does not
force a repository-wide build or apply to neighboring fixtures. A missing
registered consumer is an error rather than a silently skipped test. Native
fixture adopters must extend the consumer map and its drift test together.
An explicit `-language` filter selects only the matching consumer; default
all-language CI validates all twelve. Rename detection retains both the old and
new paths so moving the fixture cannot silently bypass this rule.

The flat `ci-gate-selection-*.json` case family separately seeds the C#,
F#, Go, and Python build-tool fronts. Their BUILD commands run the native
CI-gate fixture suites independently. This exact relation
applies to fixture additions, edits, deletions, and renamed old paths on all
platforms without a forced full build. Other fixture domains, nested paths,
and filename lookalikes do not select these roots. Missing applicable roots
fail planning; a single-language run selects only its own consumer. Detector
tests check both the emitted affected roots/toolchains and reader-map drift.

The flat `test-trigger-selection-*.json` case family independently seeds the
Go and Rust build-tool fronts, which are its only current native readers. The
relation accepts exact flat JSON case names, including deleted and renamed old
paths, while rejecting empty stems, nested paths, backslash spellings, case
variants, extensionless names, and backup suffixes. It unions those roots with
ordinary changed packages on Linux, macOS, and Windows before prerequisite
closure. Explicit language plans select only their applicable reader, and a
missing applicable reader aborts planning before any partial plan is written.
A source-reference drift test keeps the two-reader roster synchronized with
the native conformance suites.

The flat `toolchain-detection-*.json` case family likewise seeds its twelve
direct native test fronts: C#, F#, Elixir, Go, Haskell, Lua, Perl, Python,
Ruby, Rust, Swift, and TypeScript. Its exact path check includes deleted or
renamed old sources, but excludes nested, backup-suffixed, case-varied, and
sibling fixture paths. Each platform plan retains these package roots before
dependency closure, while explicit single-language plans seed only their
applicable reader. A missing reader fails before a partial plan is written;
unforced plans expose all selected roots and their eleven canonical toolchain
flags (C# and F# share `dotnet`). A source-reference test guards map drift.

The flat `source-collection-*.json` cases have three separate native reader
sets. The seven package-local cases seed C#, F#, Elixir, Go, Haskell, Lua,
Perl, Python, Ruby, Rust, Swift, and TypeScript. The thirteen `repository-` cases
seed only C#, F#, and Swift; the four `shared-input-` cases seed only C# and
F#. C# and F# enumerate every checked case, while other fronts execute only
their declared subfamilies or subsets. This exact relation schedules native
BUILD tests for fixture-only additions, edits, deletions, and renamed old
paths on detect and all three platform plans. It rejects nested and filename
lookalikes, keeps ordinary changed roots, honors explicit language filters,
and fails if an applicable native reader is absent before writing a plan.
Focused tests verify unforced affected roots and toolchain flags as well as
the direct test-source references; the neutral corpus gate remains separate.

## Metadata safety

A package's CI toolchain is normally inferred purely from its path bucket
(`packages/<language>/...`) — but a package whose own tests need a
*different* toolchain can declare it with a bare BUILD-file comment such as
`# needs-toolchain: python`. This is consulted alongside the inferred
language, not instead of it, and multiple lines are supported for a package
needing more than one extra toolchain. Only lowercase names from the canonical
CI registry are accepted. Empty, unknown, wrong-case, fused, or suffixed
lookalikes are inert; valid names retain first-occurrence order and are
deduplicated. BUILD content splits on LF, and only a CR immediately before
that LF is stripped. A final lone CR or CR before trailing ASCII whitespace
remains content, so those lookalikes are inert. Parsing is bounded to 65,536
bytes and 4,096 logical lines.

Only the platform-selected BUILD front contributes declarations:
`BUILD_windows`; `BUILD_mac` or `BUILD_linux`; then the shared
`BUILD_mac_and_linux` on Unix; then generic `BUILD`. A language-neutral
in-memory fixture suite exercises that same precedence and the affected-only
and forced-full decisions without reading a checkout or probing host tools.

Build plans carry optional platform-specific dependency graphs and affected
closures. The detect job resolves Linux, Darwin, and Windows BUILD metadata,
unions their required toolchains, and assigns shared shards from the union so
platform-only work cannot disappear from the matrix. Each build runner then
selects only its own graph and affected set. A Windows-only native prerequisite
is therefore installed and ordered on Windows without causing unrelated Unix
packages to build. Older v1 plans without platform overrides continue to use
the top-level graph and affected set. Deleting a selected platform override is
also a platform-scoped change: that runner schedules the package so the newly
selected canonical fallback cannot escape validation.

### Machine-readable platform exceptions

A platform-specific BUILD front that cannot exist on that target must not use
a free-form `echo` and then appear as `BUILT`. Reviewed exceptions use one
closed command:

```text
echo BUILD_TOOL_UNSUPPORTED:STABLE_DIAGNOSTIC_CODE -- skipped
```

The executor recognizes the complete command as data and does not run a shell.
The package is reported as `UNSUPPORTED` with the exact reason code and is not
written to the success cache. A dependent that does not declare its own
reviewed exception is `DEP-UNSUPPORTED` with `DEPENDENCY_UNSUPPORTED`. Extra
commands, shell operators, lowercase codes, and free-form skip prose do not
match the protocol. Repository-specific exception manifests additionally bind
each authorized package path to its code; the command alone is not permission
to add a new exception.

Text package metadata is decoded according to the language-neutral build-tool
contract. In particular, Lua `.rockspec` files must be strict UTF-8. Invalid
bytes stop resolution with `METADATA_INVALID_UTF8`, identify the package and
repository-relative manifest, and return CLI exit code 2 without exposing the
checkout path or silently replacing input.

Lua standalone-build validation follows the shared language-neutral fixture
contract. When a canonical `BUILD` installs repository-local sibling rocks,
an absent `BUILD_windows` is an empty Windows closure rather than a reason to
skip comparison. The validator reports every missing canonical sibling in
stable sorted order; an explicit Windows recipe may add transitive local rocks.

Cargo dependency resolution reads path dependencies from every table Cargo
compiles into the crate: `[dependencies]`, `[build-dependencies]` (and the
legacy `build_dependencies`), and the same tables under `[target.<cfg>.…]` for
any cfg, quoted (`[target.'cfg(any(unix, windows))'.dependencies]`) or a bare
triple — the union over all targets, because CI builds on several hosts. Both
entry forms count: an inline table (`name = { path = "..." }`, whose
`features` array may continue onto later lines) and a `[dependencies.name]`
sub-table with a `path = "..."` key. When a dependency uses a local source
alias together with `package = "published-name"`, the published package name
drives internal lookup. `[dev-dependencies]` in every form (they are test
triggers instead; see `internal/resolver/test_triggers.go` and "Cargo
dev-dependency test triggers" in `code/specs/12-build-system.md`), `[patch]`,
`[replace]`, `[workspace]`, package metadata, features, and registry-only
dependencies remain outside this graph contract. The exact line procedure is
the Rust paragraph of `code/specs/build-tool-conformance.md`, pinned by the
shared `resolution/rust-field-aware` case that this tool and the Haskell
front both read. Field and sub-table keys may be bare or quoted
(`"path" = "..."`). That procedure is lenient, so for every Rust and WASM
package the strict test-trigger reader also screens these tables and stops the
plan on any shape the procedure does not model (a dotted key such as
`a.path = "..."` or `build-dependencies.a.path = "..."`, an inline table
spelling a link table, `[dependencies.a.features]`, a multi-line string, a
backslash, ...). The edge reader carries its own limits (a regular file of at
most 1 MiB, one entry of at most 256 lines or 64 KiB) and joins continuation
lines in linear time. A dependency that resolves to the package itself is a
`DEPENDENCY_SELF_EDGE` diagnostic with exit status 2.

Ruby dependency resolution reads only `add_dependency` and
`add_runtime_dependency` calls on the gem specification receiver. Development
dependencies, metadata, and comments remain outside the graph. Declared gem
names are registered alongside directory-derived aliases, so valid
hyphen/underscore naming differences resolve deterministically. The shared
field-boundary fixture and complete 301-package lane resolve exactly 454 edges.

Perl dependency resolution reads only top-level runtime `requires`
declarations from each root `cpanfile`. Requirements inside test or other
phase blocks, `Makefile.PL` dependency tables, metadata, and comments remain
outside the graph. Exact `Makefile.PL` `NAME` values and current and legacy
distribution spellings are aliases only. The shared field-boundary fixture and
complete 256-package lane resolve exactly 217 total edges: 216 from
authoritative manifests and one qualified BUILD dependency.

Elixir dependency resolution reads local dependency tuples only from direct
project `deps:` lists and lists returned by block or shorthand `defp deps`
functions. Multiline tuples are accepted when they contain a quoted `path:`
option. Project and application metadata, source prose, comments, `mix.lock`,
and non-path Hex or Git dependencies cannot invent graph edges. The shared
field-boundary fixture covers direct, block, shorthand, multiline, comment,
metadata, and external-dependency cases; the complete 282-package lane resolves
exactly 472 edges.

Dart dependency resolution reads only direct package keys under the root
`dependencies:` and `dev_dependencies:` maps. Scalar constraints and nested
source maps are both valid direct entries, while nested `path:`, `git:`,
`url:`, `ref:`, and `sdk:` options, dependency overrides, comments, and
unrelated YAML fields cannot invent graph edges. Root `name:` values and
directory-derived snake-case aliases identify packages. The shared
field-boundary fixture covers these boundaries, and the complete 82-package
lane resolves exactly 67 edges.

TypeScript dependency resolution parses the root `package.json` and reads only
direct property names from `dependencies` and `devDependencies`. Exact
top-level `name` strings and directory-derived scoped or unscoped names supply
aliases. Dependency values are not followed, and peer or optional dependency
tables, scripts, nested tool configuration, nested names, and malformed JSON
cannot invent partial graph edges. The shared field-boundary fixture covers
single-line objects and adversarial decoys; the complete 470-package lane
resolves exactly 1,076 edges.

Java and Kotlin dependency resolution reads only `includeBuild("...")` calls
from root `settings.gradle.kts` files. Calls may span lines; their quoted
relative paths are normalized lexically and must exactly match a discovered
package root in the same language lane. Comments, unrelated strings,
`include(...)`, build-script coordinates, absolute paths, cross-lane paths,
and unknown targets cannot invent graph edges. Referenced targets are never
opened. Java/Kotlin source and Gradle settings/build files participate in the
package hash. The two shared field-boundary fixtures cover direct and nested
paths plus adversarial decoys; the complete Java and Kotlin lanes resolve
exactly 186 and 166 edges respectively.

OCaml dependency resolution is process-free. It reads the `depends` field from
one unambiguous root `.opam` file and top-level `libraries` fields from the
fixed `dune`, `src/dune`, `bin/dune`, and `test/dune` files. Comments, other
opam fields, Dune strings outside `libraries`, multiple root opam manifests,
unknown names, and self references cannot invent graph edges. Directory,
conventional repository, and declared opam names are aliases, with library
packages preferred over same-named programs. OCaml source, interface,
manifest, Dune, formatting, and BUILD files participate in hashing while
generated `_build` trees do not. Build plans expose `needs_ocaml`, validate
standalone prerequisite declarations, and charge the pinned OCaml toolchain
cost without executing opam or Dune.

C#, F#, and shared .NET dependency resolution reads only literal `Include`
attributes on unqualified `ProjectReference` start elements in root `.csproj`
and `.fsproj` files. Relative paths use portable separators, normalize
lexically, and must exactly match another discovered root project file in the
shared .NET scope. Comments, CDATA, processing instructions, escaped examples,
namespaced elements, package references, MSBuild properties, globs, absolute
paths, nested test projects, and unknown targets cannot invent graph edges;
referenced files are never opened. Three shared fixtures cover both language
lanes and cross-language references. The complete 198-package C# and
197-package F# lanes resolve exactly 238 and 239 edges respectively.

## Canonical discovery identities

Discovery uses only the exact bucket immediately below a `packages` or
`programs` path component. It recognizes every established implementation
lane, the emerging C, C++, and OCaml lanes, the WASM target, the Mosaic and
Twig domain languages, the Starlark build language, and the retained shared
`.NET` host bucket. Generated Dune `_build` trees are excluded before BUILD
membership, alongside the existing ecosystem output directories. Programs
keep a `programs` segment, such as
`go/programs/build-tool`, so they cannot collide with a library of the same
name. Specification fixture trees are not buildable packages.

Discovery fails closed when two directories normalize to the same identity:

```text
DUPLICATE_PACKAGE_IDENTITY: package=unknown/demo paths=code/packages/alpha/demo,code/packages/beta/demo
```

The diagnostic contains sorted repository-relative paths, never the checkout
root, and the CLI returns exit code `2`.

### Mosaic packages and the repository-wide Mosaic guards

Mosaic packages (`code/packages/mosaic/*`, `code/programs/mosaic/*`) are
ordinary graph nodes: the resolver reads the keys of the root
`[dependencies]` table of each `mosaic-package.toml` and resolves them,
within the Mosaic scope, by directory basename or `[package].name`. Editing
or bumping `mosaic-pkg-toolkit` therefore re-runs every Mosaic package and app
that requires it. Requirement strings, `[components]` exports and unrelated
tables such as `[host_assets].dependencies` never create edges. The reader
fails closed: it reads only a plain subset of TOML (one-part headers from a
fixed table list, bare keys and one-line strings in `[package]` and
`[dependencies]`), and anything else, such as `[package.meta]`,
`package.name = ...` at the root, a multi-line string, any backslash
escape), a symlinked or oversized manifest, and two Mosaic packages claiming
one name stop the plan with an error rather than dropping edges.

Some tests read the whole tree rather than their own directory. These
*repository input consumers* are listed in `repository_inputs.go` together
with the changed paths that select them. Today there is one:
`rust/mosaic-package-resolver`, whose `every_repository_requirement_is_satisfied`
and layout-binding guards walk every `mosaic-package.toml` and `.mll` under
`code/`. Any changed `mosaic-package.toml`, `.mil`, `.mll` or `.msl` under
`code/` selects it. A consumer is added to the affected set with its
prerequisites but **without its dependents**: its code did not change, only
the data it reads, and seeding it as a changed package would rebuild 72
packages (every emitter, the artifact builder, mosaic-compile, ...) for a
one-line layout edit. Selection uses raw Git paths (deletions count), honors
`-language`, and fails the plan if the consumer is missing from discovery.
It applies to Git-diff mode only; `-force` and the hash fallback already
build everything they consider changed.

`rust/warrant-grammar` is a second guard of this kind. Its `v0_compat` test
parses and checks every `.warrant` document in the repository, wherever it
lives, so any changed path ending in `.warrant` (the glob `**/?*.warrant`, a
bare `.warrant` excluded) selects it. A PR that adds an invalid document is
therefore checked by the PR that adds it, instead of failing a later unrelated
PR that rebuilds `warrant-grammar`. `*.warrant.draft` files are not documents
and do not select it. That guard selects only `rust/warrant-grammar`, with
its prerequisites; the Warrant adopters are selected by the per-crate rows
below.

The Go build-tool hash for `rust/warrant-grammar` also inventories the direct
files read by its Warrant evidence tests: top-level `code/specs/*.warrant`,
every `.warrant` under `code/specs/contracts/` (links there are refused, and any
changed path under that directory selects the package),
each immediate Rust package's `evidence.bindings`, and direct `.rs` files in
the `tests/generated` directory of bound packages. It hashes the four exact
recursive Warrant grammar/profile/vector trees and the BVMS-43/IR table files
through their separately registered routes. The direct-file inventory is
bounded by entry, path, per-file, and aggregate-byte limits; it rejects
unstable or invalid bound-package paths, and compares the discovered file and
directory snapshots before and after hashing. The bounded hasher verifies the
opened file and final path against discovery-time identity while streaming,
and keeps the existing direct-file hash frames.
The broad `.warrant` change selector still schedules the repository-wide
compatibility test, while this dynamic hash inventory covers the listed direct
reader paths rather than claiming a recursive hash of every document selected
by that guard.

A third guard is the crate's **own spec**. Every Rust crate whose BUILD runs
`gen_evidence -- --check <crate>` checks its committed evidence against the
Warrant document on the `spec` line of its `evidence.bindings`, a file outside
the package. That is either `code/specs/<crate>.warrant` or the contract
`code/specs/contracts/<crate>/<crate>.warrant`. An edit to exactly that path (no
lookalike, no `.warrant.draft`) selects `rust/<crate>`, in addition to whatever
else the spec already selected (the grammar guard above, the corpus-v2 generator
and oracle for the four corpus-v2 adopters, the lane registry rows). Before this
rule (CV2-F13) a spec-only edit selected at most those consumers but not the
crate itself, so the check first ran in some later unrelated PR. The rows are
inline `warrantEvidenceRow` entries in the repository-input table, next to the
VOS crates, which carry the same rule through `vosImplementationRow`. The table
is static, so selection and the Kiln export first bind each row to its `spec`
line through an injected reader (`warrant_evidence_rows.go`). A `spec` line of
any other shape stops selection with an error.

`TestWarrantEvidenceRowsCoverEveryEvidenceCrate` keeps the rows complete. It
reads `code/packages/rust/*/evidence.bindings` and `BUILD*`, and requires a row
named `rust/<dir>` that matches the bound document (`code/specs/<dir>.warrant`
when only a BUILD line names the crate) for every directory
with a bindings file or a `gen_evidence ... --check` line (argument order does
not matter); it also fails on a `warrantEvidenceRow` whose crate directory
exists but is no longer an adopter. Because that test reads those files, a PR
that adds an adopter must run it: the row `go/programs/build-tool` is selected
by exactly `code/packages/rust/<dir>/evidence.bindings` (one path segment). BUILD
edits are not a trigger, since that would select the build tool on every Rust
BUILD change; every adopter adds a bindings file anyway.

### Package-local files do not rebuild dependents

Adding or editing a package's root `CHANGELOG.md`, a direct
`CHANGELOG.d/*.md` shard, `required_capabilities.json`,
`effect_certificate.json`, `assurance_report.json` or `evidence/` data
(`.json`, `.cnf`, `.drat`) rebuilds that package (its BUILD may check the file)
and its prerequisites, but not its dependents, and it fires no Cargo
dev-dependency test trigger. Nothing a dependent builds or tests can read
those files; `internal/pkgmeta` lists them with the repository evidence for
each, and `package_metadata.go` wires them in exactly the way repository
input consumers are. Adding only a capability manifest and a changelog entry
to `rust/bounded-json` used to select 556 packages; it now selects 1.

The rule is deliberately narrow:

- `README.md` is not metadata: a Python dependent's `pip install -e ../<dep>`
  reads the dependency's `readme`.
- Only additions and in-place edits can be local. Change detection reports
  each path as added, modified or deleted (see "Change detection" below); a
  deletion, a rename (a deletion plus an addition) or an unknown status
  propagates, because packaging that lists a file needs it to exist in a
  dependent's build. A type change (a file that became a symlink or a
  submodule) arrives as "modified", so the tool checks the checked-out entry
  itself: a modified path that is not a regular file propagates
  (`change_kinds.go`).
- Only exact, case-sensitive names at the package root count, closed by
  type: a script under `evidence/` or a nested `CHANGELOG.d/` shard is
  source. `-validate-build-files` also refuses any BUILD, script, Cargo
  `path`/`build`, Rust `#[path]` or `include!` that executes a metadata-class
  location (`internal/validator/metadata_exec.go`).
- Local and ordinary roots come from the same platform-filtered path list, so
  the package is selected everywhere. A metadata change beside a
  `BUILD_windows` edit is local on every platform when that edit is an
  in-place edit of a Rust package's front (below); otherwise the front is an
  ordinary change on Windows only.
- Strict-glob Starlark packages keep their declared-source semantics; any
  other change in the same package, fixture seeds, forced roots and
  repository-boundary consumers propagate; `-force` and the hash fallback are
  unchanged.

**A package's own BUILD front.** An in-place edit (Git status `M`) of the
`BUILD`, `BUILD_linux`, `BUILD_mac`, `BUILD_mac_and_linux` or `BUILD_windows`
at the root of a Rust package is package-local too: the package and its
prerequisites are rebuilt, its dependents are not. A dependent compiles a
Rust prerequisite from source with its own `cargo` invocation and never runs
or reads the prerequisite's BUILD, so nothing it builds can change. Moving
the negative-control lines of eight Rust hub crates to a shared checker used
to select 803 packages and time out the Windows job at 300 minutes; it now
selects 35.

The rule is narrow on purpose:

- **Rust only.** In other ecosystems dependents consume what a
  prerequisite's BUILD run leaves behind (`lua/lexer` needs the rocks its
  prerequisites' BUILDs install; `typescript/bitset` reads
  `../test-bootstrap/dist`, which that package's BUILD compiles). The gate is
  a closed list in `internal/pkgmeta` with the evidence for each entry.
- **Only `M`.** An added or deleted front changes which file a platform
  selects, or whether the directory is a package there, and propagates.
- **Only the front the platform selects**, at the package root, by exact
  name. A nested `BUILD` or `BUILD.bak` is source.
- **Shell BUILDs only.** A Starlark BUILD declares sources and dependencies
  and always propagates.
- **Not a BUILD another package runs.** If any BUILD names a BUILD front and
  this package's directory on one line (`(cd ../x && sh BUILD)`), edits to
  this package's fronts propagate. `-validate-build-files` refuses a BUILD
  invocation that names no package directory, and any script that runs a
  BUILD front.
- **Not across the platform-unsupported protocol.** A package with
  `BUILD_TOOL_UNSUPPORTED:` in any front, or a diff that adds or removes such
  a line (one extra `git diff -G` call), propagates: marking and un-marking
  change whether dependents run.
- Any other change in the package, fixture seeds, forced roots and
  repository input consumers propagate; `-force` and the hash fallback are
  unchanged. The edited BUILD is still checked by `-validate-build-files`,
  which runs over every package on every pull request.

`-validate-build-files` also fails when a `BUILD*` file directly in a package
directory discovered for any platform (so a `BUILD_windows`-only package is
covered on Linux; nested non-package BUILD files are not checked, as the build
tool never runs them) contains `warrant_negctl.py` (the shared negative-control checker,
plain substring match, comments included) but does not declare
`# needs-toolchain: python` for the platform it serves (`_windows` as
Windows, `_mac` as macOS, anything else as Linux). Unreadable files are reported, not skipped. CI installs Python only for
packages that declare it. The check lives in
`internal/validator/negctl_python.go` because a pull request that touches only a
package's BUILD never selects this program's tests.

What this does not cover: a dependent that relies on a toolchain only its
prerequisite's BUILD declares with `# needs-toolchain:` is not re-run when
that declaration is removed. The scheduled full builds (every six hours on
Linux, daily on macOS and Windows) are the backstop.

The neutral `metadata_policy: "package_local"` diff-selection variant
(`package-metadata-selection-*.json`) pins the path rules, including the root
BUILD fronts, and `internal/graphdiff` replays it.

## Clean-checkout consumers

`-clean-consumers` catches a library change that only works because another
BUILD left output on disk (issue #24070,
[CI-S26](../../../specs/CI-S26-typescript-clean-checkout-consumers.md)). It
finds TypeScript packages whose entry points or file layout changed since
`-diff-base`, and runs their consumers' own BUILDs, each from a tree with
ignored and untracked files removed.

**It deletes files** in `code/packages/typescript`, `code/programs/typescript`
and the directories of native providers. It refuses to start when those hold
modified or untracked files. Start with `-dry-run`, which only selects:

```bash
./build-tool -clean-consumers -dry-run -diff-base origin/main
git worktree add --detach /tmp/base "$(git merge-base origin/main HEAD)"
./build-tool -clean-consumers -diff-base origin/main \
  -consumer-baseline-root /tmp/base -consumer-report report.md
```

| Flag | Meaning |
|---|---|
| `-consumer-all` | every TypeScript BUILD with an in-repo dependency |
| `-consumer-sample-seed N` | digits that order the sample |
| `-consumer-cap N`, `-consumer-budget-seconds N` | limits of the sample (30, 900; 0 is none) |
| `-consumer-shard i/n` | one part of the selection, 1-based |
| `-consumer-baseline-root DIR` | a checkout at the merge base, to tell new failures from old |
| `-consumer-report PATH` | markdown report |

Exit status: 0 no new failure, 1 new failures, 2 undecided. The workflow
`ts-clean-consumers.yml` runs it on manual dispatch only.

## Change detection

Without `-force`, the tool asks which paths changed on `HEAD` since the point
it shares with `-diff-base` (their merge base), and selects the packages those
paths belong to. It asks through the source-control port
(`code/packages/go/source-control`, spec KILN19), not by running git itself:

```text
main (change_source.go)                   the composer: the only code that
  │  gitadapter.Git{Program, RepoRoot,    names git, finds it, and starts it
  │                 Runner: gitrunner.Runner}
  ▼
internal/gitdiff ──▶ sourcecontrol.ChangesOrEverything ──▶ ChangeProvider
   paths + A/M/D                                            (the git adapter)
```

- `internal/gitdiff` imports only the port. A test checks that it imports no
  adapter, no Runner, no `os/exec` and no `fmt`. Its tests use the port's
  simulated provider, or the git adapter with a scripted Runner, wherever
  they test gitdiff's own logic.
- The git adapter (`code/packages/go/source-control-git`) decides exactly what
  git runs. Its environment is built from nothing (no system or global
  config, no lazy fetch, no grafts, no replace refs), and its arguments switch
  off every program a repository's `.git/config` can name. It refuses a
  shallow repository, whose cut history can hide committed changes. When the
  base shares no history with `HEAD` (an orphan base), it compares the two
  directly.
- `internal/gitrunner` starts exactly the command the adapter built:
  absolute program, given directory, exactly that environment, bounded
  output, null stdin, killed when the deadline passes (5 minutes). When git
  fails, the first 512 bytes of its standard error go to the build tool's
  standard error, so a log still says why.
- `main` resolves `git` once, on `PATH`, to an absolute path with every
  symlink resolved, and refuses a `git` that lives inside the repository
  being built. It compares places, not spellings: the resolved paths, and
  then the identity (`os.SameFile`) of the program's directories against
  the repository root, so a symlink, a symlinked parent, letter case, a
  bind mount or a Windows 8.3 name cannot hide a planted git. A path that
  cannot be resolved refuses.

Every failure (no git, a shallow clone, an unknown base, a timeout, output
the port refuses) is "no answer": the run falls back to the hash cache, and
`-emit-plan` to a full plan, exactly as a failed `git diff` always did. Fetch
full history (`fetch-depth: 0`) to get a diff in CI. An empty diff is an
answer: nothing to build.

Two follow-up passes still run git through `internal/gitexec`, because the
port has no neutral question for them yet: the BUILD-front `-G` marker pass
and the CI-workflow patch. So do the `ls-files` validators. Each only adds
work, and each fails closed. They run the same git as the adapter, which
`main` passes in as a `gitexec.Git{Program, Env}` value: the resolved
absolute program, and the adapter's environment built from nothing
(`gitadapter.Environment`). Nothing in `gitexec` searches `PATH` or reads
the build tool's environment, so an inherited `GIT_DIR`, `GIT_INDEX_FILE`,
`GIT_OBJECT_DIRECTORY` or `GIT_CONFIG_*` cannot redirect them, and the
operator's global and system git config is not read (#22197). The `-G` pass asks only about `base...HEAD`;
if git cannot answer that, every changed BUILD front counts as ordinary.
It never falls back to comparing the two tips, which could miss a marker
the branch removed.

## Moving off fmt

The build tool's shipped code is moving off `fmt` (KILN18 §3.5.1, issue
#21842): some hosts, such as WebAssembly, may not offer it, and where
diagnostics go is the composer's choice. New code returns errors as values (a
closed `Problem` enum and an `*Error`), hands diagnostics to an injected
`Recorder`, and keeps every sentence in the package's `messages.go` catalog,
using the shared shape of
[`code/packages/go/diagnostics`](../../../packages/go/diagnostics/README.md)
(KILN20). `internal/gitdiff` already has no `fmt`.

`TestFmtRatchet` (`fmt_ratchet_test.go`) holds the rest. It is the same gate
Kiln runs, on the same counter (`guard.CountImportRefs` from
`diagnostics/guard`). Per directory, it counts the references to `fmt`
(`fmt.Errorf`, `fmt.Sprintf`, ...) in non-test files, `testdata` included,
and compares them with `fmtBaseline` (`fmt_ratchet_baseline_test.go`). The
baseline started at 587 references in 11 directories, from 30 of the 53
non-test files; the table shows the current entries:

| Directory | References |
|---|---:|
| `.` (`main` and the root files) | 232 |
| `internal/validator` | 116 |
| `internal/hasher` | 105 |
| `internal/plan` | 34 |
| `internal/resolver` | 31 |
| `internal/cigates` | 29 |
| `internal/reporter` | 11 |
| `internal/starlark` | 7 |
| `internal/cmdrender` | 6 |
| `internal/executor` | 6 |
| `internal/discovery` | 1 |

The test fails if a count rises above its entry or a directory with no
entry uses `fmt`. It also fails if a count falls below its entry, so a
change that removes uses lowers the baseline in the same commit, and a
directory that reaches zero leaves the map. It refuses dot imports of `fmt`,
any `//go:linkname`, and any symlink, junction or other entry in the tree
that is neither a regular file nor a directory. It fails if it sees fewer
than 45 files or misses a landmark file. It sees direct uses only: a wrapper
exported by a file that already uses `fmt` is not counted, a function value
or type alias of an `fmt` name counts once, and `fmt` still reaches the
binary through the standard library and in-repo dependencies.

## Architecture

The tool is organized into seven internal packages, each responsible for one phase of the build pipeline:

1. **discovery** -- Recursively walks for `BUILD` files to find packages
2. **resolver** -- Parses ecosystem metadata including `pyproject.toml`,
   `.gemspec`, `go.mod`, `Cargo.toml`, `package.json`, `mix.exs`, `.rockspec`,
   `pubspec.yaml`, Cabal files, Gradle files, .NET project references, and
   `mosaic-package.toml`
3. **hasher** -- SHA256 hashing for change detection
4. **cache** -- JSON-based build cache (read/write with atomic saves)
5. **executor** -- Parallel execution with goroutines + semaphore
6. **gitdiff** -- change detection for incremental builds, through the
   source-control port (with **gitrunner**, the process Runner the composer
   gives the git adapter)
   (with **pkgmeta**, which names the package-local files (metadata, BUILD fronts) whose
   changes do not reach dependents)
7. **reporter** -- Terminal-friendly build report formatting

## Go concurrency advantage

The key advantage of the Go implementation over Python/Ruby is concurrency. Go uses goroutines -- lightweight user-space threads (~2KB each vs ~8MB for OS threads). The executor spawns one goroutine per package at each dependency level, with a semaphore (buffered channel) limiting actual concurrency to `-jobs`.

```go
semaphore := make(chan struct{}, maxJobs)
var wg sync.WaitGroup

for _, pkg := range level {
    wg.Add(1)
    go func(p Package) {
        defer wg.Done()
        semaphore <- struct{}{}        // acquire
        defer func() { <-semaphore }() // release
        result := runPackageBuild(p)
        results <- result
    }(pkg)
}
wg.Wait()
```

## Comparison with Python/Ruby implementations

| Feature | Go (this) | Python | Ruby |
|---------|-----------|--------|------|
| Startup time | ~5ms | ~200ms | ~300ms |
| Concurrency | goroutines | ThreadPoolExecutor | (planned) |
| Dependencies | none (static binary) | Python 3.12+ | Ruby 3.4+ |
| CI-ready | yes (commit binary) | requires interpreter | requires interpreter |

## Running tests

```bash
go test -timeout=15m -count=1 ./... -v
```

`-count=1` keeps repository integration tests fresh when they read files
outside this Go module's root. It disables successful test-result reuse while
leaving Go's compiler cache available. The local timing observations and their
environment limitation are recorded in
[`KILN-S21-go-test-cache-boundary.md`](../../../specs/KILN-S21-go-test-cache-boundary.md);
they are not a cross-platform performance claim.

D199 adds a focused required native macOS and Windows run of
`go test -timeout=15m -count=1 ./internal/resolver -v` for changes to this Go
build-tool package and its CI selector. It keeps the resolver test's existing
one-second assertion and input limits unchanged. The ordinary Linux `BUILD`
continues to run the complete Go test suite; this targeted native job is not a
full cross-platform build of every Go package. Its selector also covers the
external `resolution-go-field-aware.json` fixture consumed by resolver tests.
Selector tests pin the package and path inputs, keep unrelated Go packages out,
and run the required roll-up against selected and unselected job outcomes.

D203 corrects the resolver snapshot tests after a native Windows run exposed a
spelling mismatch between the temporary fixture root and the guarded reader's
physical path. Snapshot fixtures now canonicalize only the trusted `t.TempDir`
root; deliberate aliases and package diagnostic paths remain as constructed.
The mutation and alias-retarget callbacks are asserted before resolver results
are inspected, and the filtered-run fixture also proves one selected read.
Focused and full resolver tests plus `go vet ./internal/resolver` pass locally,
including with `TMPDIR` set to a symlink. The new native run for this head is
still pending; the previous Windows run's one-second test itself passed.

D204 fixes three OCaml bootstrap mutation cases that had used a global last
textual match after D199 added a later Go job with duplicate checkout literals.
The tests now select the owning job and step, retain attacks against both the
generic `build` and `ocaml-capability-gate` jobs, and prove the later Go job is
unchanged while all three build mutations still fail validation. The complete
OCaml toolchain-lock suite passes 60/60 locally; D199 selector, registry,
roll-up, and Go gate tests also pass. Current-head native macOS/Windows CI is
pending.

## How it fits in the stack

This is a **program** (not a library). It uses the `directed-graph` package from `code/packages/go/directed-graph` for dependency graph operations (topological sort, independent groups, transitive dependents).

## Repository build workflow

This section was moved from the root `README.md` (PF-015) so the root page can
stay a front door. Commands below run from the repository root unless noted.


The primary build tool is the Go program in
[`code/programs/go/build-tool`](./). It:

1. discovers packages through `BUILD` files;
2. evaluates Starlark build definitions where used;
3. reads ecosystem metadata such as Cargo, Go, Python, npm, Gradle, Swift,
   Ruby, Elixir, Dart, Haskell, and .NET manifests;
4. constructs the cross-language dependency graph;
5. maps a Git diff to changed packages and all transitive dependents;
6. validates declared dependencies and standalone build prerequisites;
7. schedules independent packages concurrently;
8. emits reusable and sharded build plans for CI.

`BUILD_windows` files provide legacy/platform-specific Windows commands while
the repository migrates more rules to OS-aware Starlark definitions.
`required_capabilities.json` files declare runtime/toolchain requirements for
packages that need capability-aware execution.

### Toolchains

The root [`mise.toml`](../../../../mise.toml) pins the local toolchain baseline:

- Cabal `3.16.1.0` and GHC `9.14.1`;
- Dart `latest`;
- Go `latest`;
- Gradle `8.14` and Kotlin `2.1.20`;
- Lua `5.4`;
- Python `3.12`;
- Ruby `3.4`;
- Rust `stable`.

CI installs its own explicit versions and does not depend on mise.

### Build the build tool

On macOS/Linux:

```bash
cd code/programs/go/build-tool
go build -o ../../../../build-tool .
cd ../../../..
./build-tool -root . -diff-base origin/main -dry-run
```

On Windows:

```powershell
cd code\programs\go\build-tool
go build -o ..\..\..\..\build-tool.exe .
cd ..\..\..\..
.\build-tool.exe -root . -diff-base origin/main -dry-run
```

The diff-based plan compares committed branch history with `origin/main`.
Commit or otherwise verify the intended diff before treating its affected set
as authoritative. Use the package's own `BUILD`/test command for fast,
uncommitted iteration.

Useful repository checks:

```bash
# Validate and show the affected plan without running it.
./build-tool -root . -diff-base origin/main -dry-run -validate-build-files

# Show which CI toolchains the branch needs.
./build-tool -root . -diff-base origin/main -detect-languages

# Inspect cross-language coverage and reject naming collisions.
python code/scripts/package_parity_report.py --fail-on-collisions

# Classify Python uv fronts that cannot repeat in the same checkout.
python code/scripts/python_uv_build_front_audit.py --format markdown

# Regenerate the package-to-learning coverage backlog.
python code/scripts/learning_coverage_report.py --output code/learning/COVERAGE.md

# Test the build tool itself.
cd code/programs/go/build-tool && go test ./...
```

The parity report distinguishes established implementation lanes from emerging
ones. Emerging OCaml packages are visible in JSON, Markdown, and CSV output but
do not create missing slots until the explicit promotion contract is completed.


## CI and quality gates

Moved from the root `README.md` (PF-015); the "How it's built" page will carry a
summary.

The main CI workflow uses the same build planner:

- pull requests build affected packages on Linux, and on Windows when the
  selected languages or suites require it, never on macOS;
- pushes to `main` run the same incremental, affected-package plan as pull
  requests, so merges do not each consume a full build's worth of runners;
- a forced sharded full build runs every 6 hours on Linux, plus once a day
  (00:00 UTC) on macOS and Windows too, and on demand via `workflow_dispatch`;
- Rust packages run per-package Clippy with warnings denied;
- CodeQL covers JavaScript/TypeScript, Python, Ruby, Go, and Swift, and runs
  daily and on demand rather than on every pull request;
- Miri blocks on unsafe-bearing runtime crates, with deeper integration checks
  running after merge and nightly;
- dedicated workflows test Rust-to-Node and Rust-to-Python native matrices, and
  a neural-framework conformance gate that CI reuses for the six native ports;
- publish, release, and GitHub Pages workflows ship selected artifacts.

The metadata job retains full commit/tree history and a complete source
checkout. It downloads historical file contents on demand so provenance and
dependency-baseline checks fit within the existing job budget. See the
[metadata checkout contract](../../../specs/ci-gate-registry.md#metadata-checkout-and-historical-evidence).

Packages are expected to carry tests, a README, a changelog (often sharded),
and publishable ecosystem metadata. Libraries target at least 80% coverage, with 95% preferred
for most package code.


## Site declaration Stage A

`internal/siteinputs` is a pure, inactive Stage A declaration package for two closed site rows. Its root constructors select table data only. Any future caller must independently establish and match the actual no-link canonical root and independently compute and join the package graph key before activation.

The package has no production caller and no filesystem, carrier/sidecar, CLI, SDK, cache, plan, Warrant, or activation authority. Local validation recorded seven top-level tests and 49 named nodes passing, zero skips, 95.4% package statement coverage, vet success, and Windows/amd64 plus Darwin/arm64 compile-only success. These results do not establish native execution, SDK qualification, or whole-repository coverage.

### Shared snapshot catalog and registry fixture inputs (D21e/D21l)

The `typescript/capability-ts-generator` tests retain the exact D21e catalog
inputs, `code/specs/schemas/capability_operations.schema.json` and
`code/specs/schemas/capability_operations.v1.json`. D21l adds the registry's
five runtime TypeScript sources, package manifest and lock, compiler config,
and required-capability declaration: nine exact files beside those two inputs.
The complete eleven-path union is ordered by UTF-8 path bytes and returned as
fresh owned lists.

A raw Git change to any exact path selects the existing consumer in its language
lane, including a deleted input, and adds prerequisites without dependents.
The same files participate in fallback-cache hashing and Kiln graph/plan metadata;
missing inputs or missing consumer discovery refuse. Lookalike suffixes, siblings
and nested paths do not acquire this relation. Build-source metadata grants no
runtime permission and authenticates no source origin. See
[D21e](../../../specs/D21e-shared-catalog-build-inputs.md),
[D21l](../../../specs/D21l-registry-fixture-build-inputs.md) and #22037/#22050.
