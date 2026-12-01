# KILN-S21: Verify the Go test cache boundary for repository inputs

**Status:** the accepted BUILD change is implemented and the exact two-command recipe passed on the latest merged source. Timing observations remain pinned to the earlier source and retain the environment deviation recorded below.

## 1. Source evidence

The measured Go source is unchanged from repository commit
`8ecadde5e4c219a3356d145e87abead85bba1597`; the actual experiment ran from
documentation-only HEAD `61bdba1a7d460c0110231e20bafbc9aa88f2cd01`. It used Go
`1.26.1 linux/amd64`. The owning module's absolute path in this
worktree is
`/workspace/coding-adventures/.codex/worktrees/kiln-go-test-cache/code/programs/go/build-tool`.
From that directory, `go list -f
'{{.Dir}}|{{.Root}}|{{.Module.Dir}}' .` returned that same module directory for
all three fields. The exact committed `BUILD` is:

```sh
cd /workspace/coding-adventures/.codex/worktrees/kiln-go-test-cache/code/programs/go/build-tool
go list -f '{{.Dir}}|{{.Root}}|{{.Module.Dir}}' .
```

```text
go build -o build-tool .
go test -timeout=15m ./... -v
```

The test command is package-list mode (`./...`) and has no `-count=1`. In Go
1.26.1, `-timeout` and `-v` are documented cacheable test flags. The experiment
below verified actual cache behavior with the exact command shape; the absence
of `-count` alone was not treated as proof of a cache hit.

Go's `cmd/go/internal/test/test.go` records runtime `open` and `stat` events
from the test binary. During `computeTestInputsID`, it resolves relative paths
against the test working directory, then hashes a file only if
`search.InDir(path, Package.Root)` returns a path inside that root. Otherwise
the event is ignored. Go 1.26.1's `search.InDir` checks lexical containment,
then tries `filepath.EvalSymlinks` on the path and root before returning empty
for paths that remain outside. The `Package.Root` for this module is
`code/programs/go/build-tool`, not the monorepo root.

The repository has tests that read actual files outside that module root. The
bounded witness is
`TestGoRiscvPipelineBuildFrontsRunExternalReplays` in
`code/programs/go/build-tool/repository_inputs_test.go`. It discovers the
checkout root, reads the Linux/macOS `BUILD` and Windows `BUILD_windows` under
`code/packages/go/riscv-simulator`, and asserts exact external replay commands.
For example, it requires the line
`go run ../../../specs/fixtures/rv32i-topology-v1/test-adapters/go/main.go`
in the sibling `BUILD_windows`. That file is outside the package's `Root` and
is read with `os.ReadFile`, which reaches Go's test input log through
`os.Open`.

The broader suite also uses `repositoryTriggerSnapshotFor`, which discovers
packages under the monorepo `code/` tree, and has tests that directly read
external Rust BUILD files and repository registries. A static scan found 31 Go
test files using `toolchainFixtureRepoRoot` or `findRepoRoot`; this is a lower
bound, not a complete dynamic input inventory.

## 2. Question and safety boundary

If a successful package result is cached, will Go reuse it after an external
repository file read by the test changes, while a fresh `-count=1` run detects
the changed input and fails? At the pinned source, the answer was yes. This
establishes a stale-result risk for these repository-reading Go tests. It does
not justify a cache-key rewrite or a generic external-input parser.

Execution was released after root and independent architecture review accepted
this specification. The experiment used only dedicated, owned `GOCACHE`
directories; it did not delete, clear, or repurpose the shared Go cache. It
preserved and restored exact fixture bytes and metadata. No repository source,
test assertion, or BUILD command changed during the experiment.

## 3. Cache-contract controls

In a temporary Go module with its own disposable cache, create a small control
that reads one fixed file inside the test package root and a second fixed file
outside that root, with both paths held constant through the run. Keep it
strictly as a Go test-cache contract control; it does not replace the real
repository test below or the full-module inventory measurement.

For each control, run once successfully and then repeat the unchanged command;
require a `(cached)` pass before changing any file. For the in-root control,
set the input mtime safely older than Go's two-second cache cutoff before the
seed run, so the first result is eligible for caching. Then change only the
in-root file's size and mtime, rerun the same cacheable command, and require a
fresh failure. For the outside-root
control, change only the external file after the unchanged cached replay, then
run the same default cacheable command and record whether it reports
`(cached)` and passes; run the identical command with only `-count=1` added and
require a fresh failure. Restore the files and retain all output. Use an
experiment-owned cache and constant environment throughout.

## 4. Real repository counterexample

Run this phase only after the cache-contract control succeeds. Use the full
source checkout at the pinned commit, from the exact module directory, with
Go 1.26.1, `GOTOOLCHAIN=local`, `GOFLAGS` unset, and the same environment and
`GOCACHE` for every command. Keep a byte-for-byte backup of
`code/packages/go/riscv-simulator/BUILD` and `BUILD_windows`.

1. Record whether the module-local `build-tool` output already exists. If it
   does, preserve its exact bytes and metadata and restore them after the
   experiment; never overwrite or remove an unowned pre-existing binary. Append
   one harmless blank line to the generic sibling `BUILD` before the first
   test invocation. The witness trims lines, so this does not change its
   expectation. Keep the checkout marked modified for the entire witness so
   Go's VCS `modified` build setting does not change between cache seed and
   counterexample.
2. Run the cacheable targeted witness and require a fresh pass:

   ```sh
   cd /workspace/coding-adventures/.codex/worktrees/kiln-go-test-cache/code/programs/go/build-tool
   go test -timeout=15m -run '^TestGoRiscvPipelineBuildFrontsRunExternalReplays$' -v .
   ```

3. Repeat the identical command before any further mutation and require a
   successful `(cached)` result. Retain the output proving the target test was
   not executed.
4. Remove only the exact required replay line from the sibling
   `code/packages/go/riscv-simulator/BUILD_windows`, leaving the generic
   `BUILD` newline in place. Confirm the source file and Go test binary inputs
   are unchanged and the only fixture-content difference is outside
   `Package.Root`.
5. Run the identical default command again. A stale-cache witness requires a
   successful cached package result (`(cached)`) without executing the target
   test. Preserve the raw output that proves the cache hit.

   ```sh
   cd /workspace/coding-adventures/.codex/worktrees/kiln-go-test-cache/code/programs/go/build-tool
   go test -timeout=15m -run '^TestGoRiscvPipelineBuildFrontsRunExternalReplays$' -v .
   ```

6. Run the same command with only `-count=1` added. Require the target test to
   execute and fail because the exact replay line is missing.

   ```sh
   cd /workspace/coding-adventures/.codex/worktrees/kiln-go-test-cache/code/programs/go/build-tool
   go test -timeout=15m -count=1 -run '^TestGoRiscvPipelineBuildFrontsRunExternalReplays$' -v .
   ```
7. Restore both BUILD files byte-for-byte in a `finally`/trap, verify their
   original SHA-256 values, then rerun the target with `-count=1` and require a
   pass. Restore any pre-existing `build-tool` output exactly. Remove only the
   dedicated witness cache if cleanup is needed.

Record working directory, `go list` `Root`, source/ref hashes, exact argv and
environment, cache path, output and exit for every step. Record a digest of the
inherited environment plus an explicit allowlist of non-sensitive Go settings
(`GOOS`, `GOARCH`, `GOVERSION`, `GOTOOLCHAIN`, `GOFLAGS`, `GOMOD`, `GOWORK`,
`GOCACHE`, and `GOMAXPROCS`); never dump arbitrary environment values or
credentials. Do not use `-json`, `-x`, or additional test flags in the
cacheable runs. `-json` is cacheable in Go 1.26.1, but changes the exact BUILD
argv and output format, so it is excluded from this experiment. If the default
command does not hit cache or `-count=1` does not fail, stop and record the
observed result; do not broaden the fixture mutation.

## 5. Full-module A/B cost check

After the real witness confirmed the cache boundary, the experiment measured
the cost of disabling test-result caching without replacing real repository
inputs. It used a separate dedicated `GOCACHE` and a fixed full-source checkout.
Before running
`go build -o build-tool .`, record whether that output already exists; preserve
and restore any pre-existing bytes and metadata instead of overwriting or
removing an unowned binary. Run the following from the absolute module path
above:

```sh
go build -o build-tool .
go test -c -o <owned-test-bin-directory>/ ./...
```

The first command is the exact BUILD compile step; run it once and record the
binary's hash and modification time, then hold them constant during the test
arms. The second command seeds the owned Go build cache with compile-only test
artifacts; confirm unique output names and that no test functions ran. It does
not claim to prewarm linked test binaries or successful test results (the
`go test -c` build mode differs from normal test execution). Save an immutable
cache-seed snapshot containing compile artifacts but no successful test-result
entries. Before every arm, restore that same seed into the same fixed `GOCACHE`
path.

Compare the exact original BUILD test command with the safe fresh-run variant:

```text
A: go test -timeout=15m ./... -v
B: go test -timeout=15m -count=1 ./... -v
```

Run both from the same absolute module path above.

Do not add `-json` or other flags to A: that would change the exact BUILD argv
and output format. Start with one matched A/B pair from the same compile-only
seed. If `abs(A-B)` is at least 10 seconds and at least 10 percent of A's wall
time, in either direction, complete six total arms in order A-B, B-A, A-B,
including the initial pair. Otherwise stop after the initial pair and report
the signed difference without claiming a material result. Restore the same
seed before every arm; keep the worktree path, toolchain, environment, argv,
repository inputs, and build-tool executable timestamp identical. Do not call
an empty test-result cache a warm test-result hit or a cold build.

Capture actual `go test` subprocess wall time, raw stdout/stderr and exit code.
Compare verbose terminal test names and pass/fail/skip outcomes, exact skip
reasons, and final package outcomes from the raw logs. A default arm from the
compile-only seed must execute the complete test inventory; any unexpected
`(cached)` summary makes that arm invalid. Keep only full-repository outcomes;
temporary controls are not coverage evidence.

After the arms, optionally inspect only this experiment's owned GOCACHE for Go
test-log objects beginning with `# test log\n`, counting logged `open`/`stat`
events and paths outside `Package.Root`. Do not dump environment values or
file contents, enable debug flags during timing, or build a generic cache
parser.

## 6. Decision limits and artifacts

The targeted stale-cache counterexample is a correctness result, separate from
the local timing observations. Keep the paired observations and all outcome
inventories distinct from the single-environment protocol claim. Make no
Windows/macOS timing claim from this local experiment and no memory claim from
the S19 process-tree sampler. Keep artifacts under
`/tmp/kiln-s21-go-test-cache/` and preserve the source-clean worktree after
restoring temporary files.

## 7. Results and bounded production change

The synthetic in-root control produced an unchanged cached replay, then a
fresh failure after changing the file's size and mtime. The synthetic
outside-root control produced an unchanged cached replay; after changing its
external file, the default command still passed from cache, while `-count=1`
executed and failed.

The real witness produced the same behavior. A fresh run and an unchanged
cached replay passed. After removing only the topology replay line from the
sibling `BUILD_windows`, the default command passed from cache with the same
cached output; the `-count=1` run executed and failed on that missing assertion.
Restoring the BUILD bytes and metadata followed by `-count=1` passed. The
generic and Windows BUILD files were both restored to SHA-256
`1aedbfeedceec8a5710b3a68c5369d2099aaa56d1f00e37ba3900239948fd26f`; the
worktree ended clean and the module-local build output remained absent.

The full-module arms used Go 1.26.1, PowerShell 7.7.0, `GOMAXPROCS=4`,
`GOTOOLCHAIN=local`, unset `GOFLAGS`, and a 1,611-file / 102,779,553-byte
compile-only seed with SHA-256
`ca5858cdc1edfea8be8906149d97a47f47e86a1a1917f70d6a622a0bdb5100db`. Each arm
reset the same active cache path from that seed. All six commands passed and
had identical package/test/skip outcomes: 16 packages, 1,785 passes, 2 skips,
zero failures, and zero cached package results. Exact skip output/reasons also
matched. Stderr was empty. Cgroup `oom`, `oom_kill`, and `oom_group_kill`
counters did not change; no RSS claim was collected.

| Pair | Order | A wall | B wall | A − B | Difference vs A |
|---|---|---:|---:|---:|---:|
| 1 | A-B | 119.893492723s | 61.703542533s | +58.189950190s | 48.5347% |
| 2 | B-A | 119.909401878s | 64.884078853s | +55.025323025s | 45.8891% |
| 3 | A-B | 122.925554894s | 68.146876632s | +54.778678262s | 44.5625% |

The first pair was the compliant initial screen. Pairs 2 and 3 ran in a
separate helper launch: the complete environment digest differed from the first
pair (`a9e8cd5e95b0069bb8cdea6787ac09b77c146805fb010dca784d45046edd468f` for
pair 1, `16122ec86e0755061e828cc9453b689c2e8483b1f494fda021b64be68c530d24`
for pairs 2 and 3). The recorded safe Go settings, source/ref identities, seed
digest, GOCACHE path, and Go-test command forms matched. The differing
environment variable was not identified. Therefore, pairs 2 and 3 are
within-environment corroborating observations, not part of a claimed
single-environment six-arm protocol. The median observed A−B gain was
55.025323025s (45.8891% of the corresponding A wall); this is local evidence,
not a Windows/macOS or current-main timing claim. No savings are attributed to
one particular Go cache implementation detail.

After the run, `origin/main` advanced to
`b9ec0b92a0f0f6ee0ed53a86856d2373ebb164d9`. Its Go BUILD command and targeted
witness file are unchanged, but it adds `main.go` and `main_test.go` changes;
the suite timing/counts above are pinned to the earlier `61bd...` source and do
not describe the updated suite.

The bounded production change accepted by root and implemented in
`code/programs/go/build-tool/BUILD` adds only `-count=1`:

```sh
go build -o build-tool .
go test -timeout=15m -count=1 ./... -v
```

This preserves the package set, timeout, verbosity, build command, compiler
cache, and all tests while disabling only Go's successful test-result reuse.
It keeps repository integration assertions fresh when they read inputs outside
the Go module root.

The exact recipe was validated on merged `origin/main` commit
`b9ec0b92a0f0f6ee0ed53a86856d2373ebb164d9`, with only the accepted BUILD flag
addition affecting source. `go build -o build-tool .` passed in 2.650s;
`go test -timeout=15m -count=1 ./... -v` passed in 60.341s; `go vet ./...`
passed in 2.721s. The fresh test run reported all 16 package summaries passing,
1,794 test passes, 2 skips, 0 failures, and 0 cached packages. The skips were
`TestHaskellITFWindowsFrontExitContract` (its PowerShell/cabal exit contract is
run on Windows CI) and `TestShellCommandPreservesEmbeddedQuotesOnWindows` (a
Windows process-launch regression). Test stdout/stderr and the normalized
inventory are retained under `/tmp/kiln-s21-go-test-cache/final-validation/`.
These current-source command times are validation records only; they are not
compared causally with the earlier pinned-source A/B observations, whose test
inventory was different.
