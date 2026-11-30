# KILN-S21: Verify the Go test cache boundary for repository inputs

**Status:** specification draft; no test run, fixture mutation, or benchmark has been performed.

## 1. Source evidence

This audit is pinned to repository commit `8ecadde5e4c219a3356d145e87abead85bba1597`
and Go `1.26.1 linux/amd64`. The owning module's absolute path in this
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
1.26.1, `-timeout` and `-v` are documented cacheable test flags. This proposal
will verify actual cache behavior with the exact command shape; it does not
assume that the absence of `-count` alone proves a hit.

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
the changed input and fails? A positive result would establish a stale-result
risk for these repository-reading Go tests. It would not justify a cache-key
rewrite or a generic external-input parser.

All execution described below is blocked until root and independent
architecture review accept this specification. Use only a dedicated,
experiment-owned `GOCACHE` at a fixed path. Never delete, clear, or repurpose
the user's shared Go cache. Preserve exact source bytes and restore every
temporary fixture mutation in a `finally`/trap. No repository code, test
assertion, or BUILD command is changed by the experiment.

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

Only if the real witness confirms the cache boundary, measure the cost of
disabling test-result caching without replacing real repository inputs. Use a
separate dedicated `GOCACHE` and a fixed full-source checkout. Before running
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

The targeted stale-cache counterexample is a correctness result; report it
separately from timing. The initial full-module pair is only a screen for
material cost. If the six arms run, report all three paired values and retain
the complete test/package outcome inventories. Make no Windows/macOS timing
claim from this local experiment and no memory claim from the S19 process-tree
sampler. Keep artifacts under `/tmp/kiln-s21-go-test-cache/` and preserve the
source-clean worktree after restoring the temporary files.

This commit records the proposal only. Root and independent architecture
review must accept it before creating temporary fixture source, mutating the
external BUILD file, running the cache witness, or starting any timing arm.
Any production adjustment, such as changing the BUILD command, requires a
separate specification and review after these measurements.
