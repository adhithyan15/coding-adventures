# KILN-S19: Parallelize two independent repository input tests

**Status:** local experiment completed on 2026-11-30; the two-line candidate was rejected by the predeclared threshold and reverted.

## 1. Goal and evidence

The Go build tool's required pull request path needs shorter real test time without
dropping repository coverage, combining assertions, caching repository reads, or
substituting a synthetic package inventory. S18 profiled the complete legacy Go
module on Linux at `e4d48eacf1cc78bed98fcad766d948b9fe3235d9` with Go 1.26.1,
`GOMAXPROCS=4`, and the ordinary `go test -timeout=15m -count=1 -json ./...`
command. The attempt with the required PowerShell path present had 1,785
terminal test outcomes: 1,783 passed, 0 failed, and 2 Windows-only tests were
skipped, in 76.926 seconds of subprocess wall time. It is a warm/mixed
compile-cache Linux observation, not a cold build or a Windows/macOS timing
claim.

The largest observed tests were:

| Test | S18 elapsed | S19 treatment |
| --- | ---: | --- |
| `TestDSPFiltersBootstrapChangesSelectTheirConsumers` | 23.12 s | candidate for parallel scheduling |
| `TestTwigHistoricalWebHTTP09SourceAndVectorsAreExactInputs` | 19.76 s | candidate for parallel scheduling |
| `TestRepositoryProofToolDiffClosureSurvivesTypeScriptExecutionFilter` | 7.79 s | unchanged |
| `TestBoundedJSONDevDependencySelectsRustDSPFilters` | 6.28 s | unchanged |

The S18 CPU profile found the DSP test's resolver path dominated by fresh
filesystem enumeration. This proposal changes only when two tests execute; it
does not claim that disk contention will permit a speedup.

## 2. Exact source scope

The tested candidate consisted only of a first-statement `t.Parallel()` call
in each of these existing top-level test functions:

- `code/programs/go/build-tool/checked_dsp_bootstrap_inputs_test.go`:
  `TestDSPFiltersBootstrapChangesSelectTheirConsumers`
- `code/programs/go/build-tool/historical_web_twig_fixture_inputs_test.go`:
  `TestTwigHistoricalWebHTTP09SourceAndVectorsAreExactInputs`

No test statements, order, subtests, assertions, fixtures, test data, resolver
behavior, CLI behavior, or production code may change. `TestRepositoryProofToolDiffClosureSurvivesTypeScriptExecutionFilter`,
`TestBoundedJSONDevDependencySelectsRustDSPFilters`, and every other test remain
serial as currently written. No additional tests receive `t.Parallel()` in S19.

The existing `repositoryTriggerSnapshotFor` helper uses a `sync.Map` and
`sync.Once`, and returns independently cloned package slices, graph nodes and
edges, and trigger slices. DSP's Windows annotation mutation is confined to its
local cloned package data. Twig writes its derived fixture data under its own
`t.TempDir()` and reads the repository. The two candidate test bodies and
examined helper paths do not change `os.Args`, `flag.CommandLine`, stdout,
stderr, process environment, current directory, package registries, or tracked
repository files. No existing `t.Parallel()` callers were found in the module
at the S19 base source head. This review supports a bounded experiment, not a
general promise that arbitrary repository tests are parallel-safe.

## 3. Required safety checks

Before timing, run the focused race check against the two candidates and the
snapshot isolation test, using the real checkout:

```sh
go test -race -count=2 -parallel=2 -shuffle=20261130 -run '^(TestDSPFiltersBootstrapChangesSelectTheirConsumers|TestTwigHistoricalWebHTTP09SourceAndVectorsAreExactInputs|TestRepositoryTriggerSnapshotReturnsIsolatedCopies)$' .
```

Also run this focused scheduling probe and retain its stdout, JSON events, and
shuffle seed:

```sh
go test -count=2 -parallel=2 -shuffle=20261130 -json -run '^(TestDSPFiltersBootstrapChangesSelectTheirConsumers|TestTwigHistoricalWebHTTP09SourceAndVectorsAreExactInputs)$' .
```

Verify from the events that both tests execute twice, that the parallel tests
pause and resume as expected, and that their running intervals overlap. Run
the same focused probe with `-count=1 -parallel=1 -shuffle=20261130` to confirm
both tests and results under the serial scheduler. These probes are safety
evidence, not performance measurements.

If the race check fails, either probe omits a candidate, their JSON events do
not show actual overlap at `-parallel=2`, or any test outcome changes, stop and
do not proceed to the timing experiment.

## 4. Paired full-module experiment

Use one fixed, full-source worktree at one immutable source commit, Go 1.26.1,
`GOMAXPROCS=4`, the same PowerShell 7.7 path, and identical environment and
compile-cache policy throughout. Record tool versions, source hashes,
environment, cache state, and each exact command. A is the clean base tree; B
is that same tree with only the two calls from section 2 applied. Switch between
them in place, restore the clean tree after each B arm, and record the source
hash before each measured command. Prewarm compile cache for both source
variants with a compile-only `go test -run '^$' ./...`; do not run tests as part
of prewarming. This is not a cold-cache claim.

The only source difference between baseline and candidate is the two
`t.Parallel()` calls specified in section 2. Run three matched full-module
pairs in this predeclared order:

1. A then B
2. B then A
3. A then B

where A is unchanged source and B is the candidate. For every arm, run the same
full command from the module root:

```sh
go test -timeout=15m -count=1 -json ./...
```

Time the actual `go test` subprocess with a wrapper started inside the module
workspace; do not include unrelated waiting or polling. Retain raw JSON,
stderr, exit status, exact process wall time, sampled process-tree RSS, cgroup
memory current/peak and OOM event deltas where available, and all artifacts
under `/tmp/kiln-s19-parallel-repo-tests/`. Do not purge caches between arms,
change heap/worker settings, or remove generated test behavior.

For every arm, compare normalized terminal outcomes: the multiset of package
and test names with pass/fail/skip status, exact skip reasons, and final package
outcomes. Require zero failures, zero missing/extra terminal outcomes, and
unchanged package outcomes. Do not compare raw JSON event counts: `pause`,
`cont`, elapsed-time, and output events can intentionally differ when these
tests run concurrently. Separately confirm from JSON timestamps that the two
candidate tests overlap in B. Record each arm's whole-module wall time; do not
substitute the two test durations or sum package times for the module's elapsed
time.

## 5. Decision rule and limits

Keep the two-line scheduling change only if all safety and inventory checks
pass, the median of the three paired whole-module wall-time improvements is at
least **10 seconds and 10 percent**, and B is faster in at least **two of the
three** pairs. Report all pair values, not only the median. Any OOM, flaky
outcome, or material memory pressure blocks adoption pending coordinator review;
in particular, a candidate process-tree peak above 1 GiB or more than twice its
matched A arm requires review. No performance result is presumed by this
specification.

This experiment says nothing about Windows or macOS speed. Hosted CI remains
authoritative for those platforms. If the local criteria do not pass, revert the
two scheduling calls and record the result; do not expand S19 to more tests,
cache repository state, fuse test cases, narrow the real repository inventory,
or change test assertions to chase the threshold.

## 6. Approval boundary

Root and independent architecture review accepted this specification before
the source edit and experiment. The candidate was reverted after it missed the
predeclared performance threshold. This report is retained in a documentation-
only PR; executable code and workflows are unchanged.

## 7. Local experiment result

The controlled experiment ran in one full-source worktree at pinned
`origin/main` `fd99e655e71fdb09d545bfeff803e4883bf2cf76`, with the same absolute
checkout path for both variants. A used the two test files from the docs-only
base `cf616ac965e4950b9fe90eea2a2e679a94b82d52`; B used candidate commit
`9d68559e6934a887273e73cf647c602099402d88`. The candidate changed only the two
calls in section 2. Every measured arm ran at HEAD `9d685...`; only those two
working-tree files were switched between the A and B blobs. `origin/main` and
all other source inputs stayed pinned throughout the six arms.

The environment was Go 1.26.1, PowerShell 7.7.0, `GOMAXPROCS=4`,
`GOTOOLCHAIN=local`, and `GOFLAGS` unset (effective `go env GOFLAGS` empty).
`GOCACHE` was `/home/agent/.cache/go-build`; `GOMODCACHE` was
`/home/agent/go/pkg/mod`. The effective environment fingerprint was identical
for all six arms (`d09a282993b13588f44760182192bd05fd22c843f849d8c9164cc0901022f25e`).
The SHA-256 of the two test files was identical within each variant:

| Test file | A source SHA-256 | B source SHA-256 |
| --- | --- | --- |
| `checked_dsp_bootstrap_inputs_test.go` | `7916d2665c090599444278b8e10d58ae1477b4d223863a5b33abe81056cefff6` | `6a0478a32650b90b601bf91e94b9118be168ae3afd2566296916f4aeb8b4d5b5` |
| `historical_web_twig_fixture_inputs_test.go` | `376c07aa361f81afd3d5b4451e526572b0ec834530a291aea9591ea1f019cf59` | `74881021685593a8b5aff3d25cd7bc36daebcc2344f483497c3764ddf0c95ec2` |

The A working-tree diff against the fixed HEAD had SHA-256
`731496ed055b25e092ffcc7c3997cffe2536b4db8511a62624757f50c9f90971`; B was
clean at HEAD. Both variants passed the compile-only prewarm command
`go test -run '^$' ./...`; that command did not run tests. The measured command
was the full module command from section 4 with `-count=1`, so test-result
caching was disabled. This is a warm/mixed-cache Linux result, not a cold build.

| Arm | Variant | Go subprocess wall |
| ---: | :---: | ---: |
| 1 | A | 62.707 s |
| 2 | B | 58.830 s |
| 3 | B | 59.016 s |
| 4 | A | 62.080 s |
| 5 | A | 60.650 s |
| 6 | B | 55.943 s |

All six arms exited successfully with empty stderr. Each arm had 1,785 terminal
test outcomes: 1,783 passed, 0 failed, and these same two platform skips:
`TestHaskellITFWindowsFrontExitContract` (PowerShell/cabal exit propagation is
exercised on Windows CI) and
`TestShellCommandPreservesEmbeddedQuotesOnWindows` (the regression requires a
real Windows process launch). All 16 package outcomes were `pass`. The complete
normalized package/test terminal multisets, exact skip reasons, package
outcomes, argv, working directory, Go environment, and environment fingerprint
matched across arms. Every B arm emitted one `cont` event for each candidate;
their test intervals overlapped in all three B arms.

| Pair | A wall | B wall | Gain | Gain percent |
| ---: | ---: | ---: | ---: | ---: |
| 1 (A then B) | 62.707 s | 58.830 s | 3.877 s | 6.18% |
| 2 (B then A) | 62.080 s | 59.016 s | 3.065 s | 4.94% |
| 3 (A then B) | 60.650 s | 55.943 s | 4.707 s | 7.76% |

B was faster in all three pairs. The median paired gain was **3.877 seconds**
and **6.18 percent**, below both required thresholds of 10 seconds and 10
percent. The result therefore fails the predeclared adoption rule; the two
`t.Parallel()` calls were reverted in commit
`fb5c6ae06ea2c4bfa5afac7f4b7f64b82f3c6b9c` (verified with `git rev-parse`).

The focused race probe also passed twice with both candidates and
`TestRepositoryTriggerSnapshotReturnsIsolatedCopies`. The focused shuffled
parallel probe passed both iterations with overlap; the serial probe passed
without overlap.

Memory evidence is **invalid for a process-tree peak claim**. The container's
virtualized `/proc/<pid>/task/*/children` files were empty even while `ps`
showed `build-tool.test` as a child of `go test`; the sampled 29–33 MiB values
therefore covered only the Go parent process. Cgroup counters were collected
from shared `/sys/fs/cgroup` (16 GiB limit); their peak was pre-existing and
not attributable to one arm. The recorded `oom` and `oom_kill` deltas were
zero, but these shared counters do not establish per-arm memory safety. No
memory-pass conclusion is made. The run was not repeated with a replacement
sampler because the measured speed already failed the adoption threshold.

Raw arm stdout/stderr, per-arm source diff and hashes, environment, cgroup
counters, and parsed summaries are retained locally under
`/tmp/kiln-s19-parallel-repo-tests/`. These local measurements apply only to
the pinned `fd99e655` source. The worktree later merged newer `origin/main`
`2073a9b0bbd69bebdd81a4e27382d72a5da374ac`; no timing claim is made for that
later source state. There is no Windows or macOS performance claim.
