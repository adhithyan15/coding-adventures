# KILN-S19: Parallelize two independent repository input tests

**Status:** specification draft; source changes and measurements are not yet authorized.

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

The implementation, if approved after this spec, is limited to a first-statement
`t.Parallel()` call in these existing top-level test functions:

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

This commit records a proposal only. Root and independent architecture review
must accept the specification before source edits, focused race/scheduling
checks, or full-module timing runs begin. The final implementation head must
receive root and security review before any push. No PR or production workflow
change is part of this specification.
