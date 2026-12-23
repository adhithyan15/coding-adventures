# Build Plan Sharding

## Goal

The build system must scale from thousands of packages to tens of thousands of
packages without requiring one CI runner to hold every build artifact at once.
A single monorepo build plan is still the source of truth, but that plan can be
split into multiple independently executable shards.

This document defines target behavior. Sharding is currently implemented most
completely by the Go build tool; final cross-language requirements and
deterministic fixtures are defined by
[`build-tool-conformance.md`](build-tool-conformance.md).

## Model

The detect job computes the normal build plan:

1. discover packages
2. evaluate BUILD/Starlark metadata
3. resolve the dependency graph
4. determine the affected package set, or all packages in force mode
5. compute toolchain requirements

It then partitions the scheduled packages into shard roots. For every shard,
the build tool expands those roots with their transitive prerequisites. This
means each CI runner receives a prerequisite-closed DAG slice and does not need
artifacts from another runner.

Shards may duplicate prerequisite packages. Correctness and runner isolation
come first, so duplication is always permitted. How much of it there is depends
on the assignment strategy below, and in practice it decides whether a shard
fits its time and disk budget.

## Assignment strategies

### v1: packages by heuristic cost

The original strategy, pinned by the cross-port conformance fixtures
(`build-tool-conformance.md`, "Sharding"): scheduled packages are sorted by a
heuristic cost and each goes to the shard with the lowest direct-root cost.
Prerequisites are added afterwards. Nothing steers a package towards the shard
that already holds its prerequisites, so every shard ends up rebuilding a large
share of the shared core. On main's 2026-10-18 plan (5,327 packages, 15
shards) every shard was assigned ~355 packages and expanded to 872-1,131,
for 14,878 package builds: 2.8x the repository.

### v2: closures by measured duration (`-shard-weights`)

Selected by passing a `ci-package-durations-v1` file
(`code/specs/data/ci-package-durations.json`, produced by
`code/scripts/ci_package_durations.py` from the Build Report each shard prints):

```json
{
  "schema": "ci-package-durations-v1",
  "unit": "seconds",
  "source": { "runs": ["39139594621"], "statistic": "median of BUILT rows" },
  "durations": { "rust/regex-engine": 1150.0, "python/zstd": 289.3 }
}
```

1. Each package weighs its measured seconds. An unmeasured package weighs its
   toolchain's median; a toolchain with no measurement falls back to the v1
   cost scaled by the median seconds-per-cost-unit. Every weight is at least
   0.1s.
2. The *fair share* is the summed weight of every package some root needs,
   divided by the shard count, plus 5%.
3. Scheduled packages are visited heaviest prerequisite closure first (ties by
   name). A package already present in a shard is assigned directly to the
   lightest such shard. Otherwise, among shards that stay within the fair share
   after adding the closure members they lack, the one lacking the least weight
   wins (then the lighter shard, then the lower index). If none stays within
   it, the shard with the lowest resulting load wins.
4. `package_names` is the union of the closures placed on the shard;
   `estimated_cost` is its load in whole seconds.

The result keeps every v1 guarantee: deterministic, exactly one direct
assignment per scheduled package, prerequisite-closed, toolchains computed from
the closed shard, stable indexes and names. On the same 2026-10-18 plan it
makes 5,908 package builds, with every shard at 69 serial minutes (v1:
134-233). An unreadable or malformed weights file is an error
(`SHARD_WEIGHTS_UNREADABLE`, `SHARD_WEIGHTS_INVALID`), never a silent return to
v1.

v2 is implemented by the Go build tool only. Other ports conform to v1;
porting v2 is not a parity requirement until its fixtures exist.

## Plan Fields

`build-plan-v1` remains the base schema. Sharding is additive through the
optional `shards` field:

```json
{
  "shards": [
    {
      "index": 0,
      "name": "shard-1-of-5",
      "assigned_packages": ["ruby/twig"],
      "package_names": ["ruby/interpreter-ir", "ruby/vm-core", "ruby/twig"],
      "languages_needed": { "ruby": true },
      "estimated_cost": 17
    }
  ]
}
```

`assigned_packages` are the packages directly assigned to the shard.
`package_names` are the assigned packages plus their prerequisites. The build
job executes `package_names`.

An incremental Linux pull-request pilot may also carry a separate optional
`pr_shards` array. These entries partition only the Linux affected set; they do
not replace `shards`, which remains the shared platform union used by forced
full builds. The field is emitted only when the explicit PR-adaptive planning
flag is enabled and a beneficial partition can be proven.

The same flag may also emit `windows_pr_sharding_selected` and
`windows_pr_shards`: an independent partition of the Windows affected set,
described in "Adaptive Windows pull-request sharding" below. The two
partitions never share entries; each is validated against its own platform
state.

## CLI

Emit a sharded plan and GitHub Actions matrix data:

```bash
./build-tool \
  -root . \
  -diff-base "$BASE" \
  -emit-plan build-plan.json \
  -shard-count 5 \
  -emit-shard-matrix
```

Run one shard:

```bash
./build-tool \
  -root . \
  -plan-file build-plan.json \
  -shard-index 2 \
  -validate-build-files \
  -language all
```

Force mode is represented in the plan when the detect job runs with `-force`.
Consumers may also pass `-force` with `-plan-file`; that overrides the plan's
affected package list and rebuilds the selected shard.

## CI Shape

Sharding is reserved for forced full builds: periodic scheduled `main` builds
(running every 6 hours, Linux only), manual workflow dispatches with `full_build`,
and a pull request carrying the `ci-full-build` label (so a change to the main build itself
can be proven before it merges; label, then push). Standard pull requests and
ordinary `main` pushes run the normal incremental affected-package build plan without
a shard index, keeping feedback fast and reserving runner capacity.

For forced full builds, the detect job emits `build_shards`, a compact JSON array
for a GitHub Actions matrix. The CI workflow turns those shard entries into
Ubuntu runner jobs:

```yaml
strategy:
  matrix:
    include: ${{ fromJSON(needs.detect.outputs.build_matrix) }}
```

Each sharded job downloads the same `build-plan.json` and passes
`-shard-index ${{ matrix.shard_index }}`.

### Adaptive Linux pull-request pilot

The detect job opts into this policy only for `pull_request` events. It runs
once after all platform overrides have been computed and before the plan is
written. Other events, forced builds, CI-gate fallback-to-force plans, and
plans with a null or empty Linux affected set keep their existing routing.
A macOS leg appears only when the macOS-only suites gate selects it, and it
then keeps its existing unsharded affected-package plan. The Windows leg is
split, or not, by its own policy (next section). This pilot adds at most three
Linux rows.

The pilot uses the existing measured-weight platform sharder with the Linux
platform state only. It considers at most two shards first, then three, and
emits `pr_shards` only if all of these hold:

1. The Linux affected set has at least 64 packages and its one-worker weighted
   closure estimate is at least 1,800 seconds.
2. Every package weight is resolvable by the existing duration-file fallback
   ladder, and the candidate has non-empty Linux work on every emitted shard.
3. The largest candidate shard estimates strictly below 80% of the one-shard
   baseline.
4. The sum of the candidate shards' weighted serial seconds is at most 130%
   of the one-shard baseline. The package-occurrence ratio is also capped at
   130% as a secondary guard against excessive duplication of cheap packages.

Any unknown input, invalid partition, or candidate that misses a threshold
keeps the existing single Linux job. The matrix is built from the persisted
`pr_shards`, with contiguous unique indexes and non-empty assigned and closure
sets checked before it is emitted. A worker row carries `pr_shard: true` and
its index; it does not set the full-build `sharded` marker, so the main-build
OCaml/toolchain setup rules remain unchanged. When Windows is not split, the
unsharded Windows PR row remains on `windows-2025` with `sharded: false`,
`pr_shard: false`, and `shard_index: -1`. Repository metadata validation pins these matrix fields
together with the runner and must reject a missing or changed `pr_shard` value;
adding this field must not relax its other runner, setup-action, or SDK
assertions. The worker must load the plan in
strict PR-shard mode, require its assigned index, and fail on missing or
malformed plan data instead of falling back to discovery or silently running
no packages. Each worker uses the normal incremental build options
(`-plan-file`, `-shard-index`, `-clippy`, `-validate-build-files`, and
`-language all`), with no force flag. Global validation still runs per worker
in this pilot. The stable CI gate requires the aggregate `build` matrix to
succeed whenever the persisted plan selects PR sharding.

This pilot changes only Linux package-build execution. Separate acceptance
suites and native OS jobs keep their existing conditions and platform
coverage; repeated global validation and splitting macOS PR builds are
separate work. Splitting Windows PR builds is the next section.

### Adaptive Windows pull-request sharding

Added 2026-12-22. PR #21934 changed three shared Rust crates (`lexer`,
`parser`, `grammar-tools`); its single `build (windows-2025)` job built 879
affected packages and was cancelled at GitHub's 6-hour job limit after 5h22m in
"Build and test affected packages", about 99% done, while the same run's Linux
leg finished as two pilot shards in 2h45m and 3h28m. One Windows runner cannot
hold a deep Rust change, so the Windows leg gets the same evidence-bounded
split as Linux.

**When.** The same detect invocation and the same opt-in flag
(`-adaptive-pr-sharding`, `pull_request` events only) plan Windows right after
Linux. The two decisions are independent: either, both or neither leg may be
split. Forced builds, CI-gate fallback-to-force plans and null or empty Windows
affected sets keep their existing routing.

**What is planned.** The Windows affected set and dependency edges come from
`platform_overrides.windows` (the top-level state when the override is
absent), never from the Linux state, because `BUILD_windows` files add and
remove native prerequisites. The partition is computed by the same
measured-weight sharder with the same candidate order (two shards, then three)
and is emitted only if all the Linux thresholds hold, measured in
Windows-scaled seconds:

1. at least 64 affected packages and a one-worker closure estimate of at least
   1,800 Windows seconds;
2. at least one package in the closure has a measured duration, and every
   emitted shard has non-empty assigned and closure sets;
3. the largest shard estimates strictly below 80% of the one-shard baseline;
4. the summed shard estimates, and the package-occurrence count, are each at
   most 130% of the baseline.

**Weights.** `ci-package-durations.json` has no per-OS keys; its medians come
from the Linux shards of main's full build. Windows reuses them, with the
existing fallback ladder (toolchain median, then scaled heuristic cost) for
unmeasured packages, and multiplies every resolved weight by a Windows factor
of **1.3**. The factor comes from the two most recent daily cross-OS full
builds with complete reports, which build the same shard indexes on both OSes
at one commit (runs 50723490048 and 50575704781, 15 Linux and 15 Windows Build
Reports each). Comparing the median `BUILT` duration of each package measured
on both OSes, the summed Windows seconds were 1.260x and 1.263x the summed
Linux seconds (6,097 and 5,867 packages). The per-package median ratio is
higher (1.56) because cheap packages pay a fixed Windows process-start cost,
and Rust is 1.52x and 1.30x. 1.3 is the summed ratio rounded up. #21934's
Windows job was cancelled before it printed a Build Report, so it supplies no
per-package samples.

Uniform scaling does not change which shard any package lands on: the fair
share scales with the weights, and thresholds 3 and 4 are ratios. The factor
changes only the absolute 1,800-second floor of threshold 1 (a Windows split
starts at about 1,385 Linux seconds) and the `estimated_cost` values recorded
in the plan. When per-OS durations are added to the durations file, Windows
reads its own medians and the factor is retired; that is follow-up work, not
part of this change.

**Plan fields.** A selected partition is persisted as
`windows_pr_sharding_selected: true` plus `windows_pr_shards`, separate from
the Linux `pr_sharding_selected` and `pr_shards`. Ordinary plans omit both
fields. Detect publishes `windows_pr_sharded=true|false` next to
`pr_sharded`.

**Shard count and matrix size.** Windows uses two or three shards, like Linux.
A pull-request matrix therefore has at most six rows, three Linux and three
Windows, plus one macOS row when the macOS-only suites gate selects it (seven in
all). Windows-hosted runners are not the
saturated pool, and each Windows shard replaces hours on one runner with a
bounded fraction of that work. The 360-minute Windows step ceiling and the
6-hour job limit are unchanged.

**Rows.** The matrix planner revalidates the persisted Windows partition the
same way as the Linux one (schema, not forced, contiguous unique indexes,
non-empty sets, prerequisite closure under the Windows edges, assignments that
exactly cover the Windows affected set) and emits one row per shard:

```json
{"os": "windows-2025", "label": "windows-2025 pr-shard-1-of-2", "sharded": false, "pr_shard": true, "shard_index": 0, "package_count": 519, "languages": ["rust"]}
```

Windows shard rows replace the single Windows row only when the Windows leg is
selected at all and its affected-package build step will run (one of
`needs_swift`, `needs_elixir`, `needs_dotnet`, `needs_ocaml`,
`run_build_windows_os_suites` or `run_build_windows_recipes`). Without that
step a Windows row runs only setup and the one-off steps below, so splitting
it would only multiply setup; the planner then keeps the single unsharded
`windows-2025` row exactly as today. A small Windows affected set keeps that
row exactly as today too.

**Workers.** A Windows shard row runs the same Windows setup steps as the
unsharded row and the same build command, with `-pr-shard-worker -shard-index
N`. On Windows the worker validates `windows_pr_shards` against the Windows
platform state, requires its index, and fails on a missing, unselected,
forced or malformed plan instead of falling back to discovery. On Linux the
worker keeps reading `pr_shards`. macOS still rejects `-pr-shard-worker`.

**One-off Windows steps run on the primary Windows row.** Nineteen Windows
steps do not depend on which packages a shard builds: they run fixed suites or
build a fixed or language-wide selection. Repeating them on every shard would
add runner time and could double native receipts. Each runs only on the
*primary Windows row*, the row where
`matrix.pr_shard != true || matrix.shard_index == 0`: the unsharded row, Windows
PR shard index 0, and (unchanged) every row of the daily cross-OS full build,
whose rows carry `pr_shard: false`. The steps are: the ADJ Windows Job
containment tests, the MSVC environment bootstrap test, the four MSVC C/C++
validations (bounded JSON and dense training, C and C++), the selected VOS core
native runtime and its outcome guard, the Warrant negative-control wrapper
tests, the native Warrant PID relation report, the Windows Swift package
build, LANG Windows native execution, Venture Windows acceptance, the four
Mosaic TaskApp WinUI/XAML steps and their failure-diagnostics upload, and
Clippy for the Windows-only Rust crates. Setup, PATH and toolchain steps, the
tracked Cargo-config identity diagnostics, and the affected-package build
itself run on every Windows row. The planner asserts that whenever Windows
rows exist exactly one of them is primary, and a workflow contract test
classifies every Windows step of the build job as one-off or per-row, so a
new Windows step must be classified before it lands, and a one-off step whose
row condition drifts, so it runs on no row or on more than one, fails the test.

**Gate.** The CI gate receives `WINDOWS_PR_SHARDED` from detect and requires
the aggregate `build` result to be `success` when it is `true`, exactly as it
does for `PR_SHARDED`. The aggregate covers every shard, so one failed or
cancelled Windows shard fails the gate. Roll-up test harnesses seed
`WINDOWS_PR_SHARDED=false` for ordinary cases; no production default is added.

**Fail closed.** Detect reporting a Windows split that the persisted plan does
not contain, a plan selecting one that detect did not report, an unreadable
plan, or a partition that fails revalidation all stop the matrix planner. The
VOS core rule in [`ci-gate-registry.md`](ci-gate-registry.md) is amended
(2026-12-22, owner decision) from "exactly one unsharded Windows row" to
"exactly one Windows row runs the VOS runtime step", the primary row above.

**Reviewed consumers.** The Windows rows change the `Plan build matrix` run
block, so the OCAML03 digest pin (`GENERIC_MATRIX_PLAN_RUN_SHA256`) moves to
the reviewed new block, as described under "Reviewed workflow-contract
consumers"; its OCaml fragments stay checked. The Elixir Windows metadata
audit keeps pinning the unsharded Windows row and also pins the Windows shard
row's runner, `pr_shard: true` marker, index and label, so a shard row with a
missing or changed `pr_shard`, runner or index fails it.

**macOS stays unsharded.** A pull request gets a macOS row only when the
macOS-only suites gate selects it, and that row is never split. This is
deliberate. macOS runners are badly
saturated (pull-request jobs have queued for more than five hours), and extra
macOS rows would lengthen every queue. Splitting macOS PR builds is future
work, to revisit when macOS capacity allows.

### Reviewed workflow-contract consumers

The adaptive planner changes the `Plan build matrix` run block in
`.github/workflows/ci.yml`. OCAML03 deliberately pins that exact block with
`GENERIC_MATRIX_PLAN_RUN_SHA256`, in addition to checking the OCaml routing
fragments. A planner expansion must continue to fail closed until a reviewer
has checked the complete new block and approved its exact digest. Keep the
`NEEDS_OCAML` input, language list, OCaml eligibility, and the separate setup,
bootstrap, and serialization assertions intact; do not remove or broaden the
digest check to make an unrelated workflow edit pass.

The OCaml serialization regression fixture must inject its `-jobs 1`
counterexample at the current incremental build command site. The workflow now
stores its optional arguments in Bash arrays, so mutation anchors must track
that active command shape and the injected variable must be part of the
validator's input. A stale assignment-string anchor is a fixture failure, not
a reason to drop the negative case.

The final CI gate receives the detector's `pr_sharded` selection as
`PR_SHARDED`. The gate requires the aggregate build result to be `success` when
the value is `true`; `false` leaves the existing ordinary build-result rules in
force. The actual-shell test harness must seed `PR_SHARDED=false` for ordinary
cases and exercise the selected case with both successful and unsuccessful
aggregate results. This is a test environment default only: do not add a
production shell default that can conceal a missing detector output.

When changing this workflow block, validate the OCaml lock contract first,
then run the remaining static metadata-job workflow consumers that appear
after it in `.github/workflows/ci.yml`, including CI-gate registry and verdict
contracts and the platform acceptance wiring checks. The workflow is a shared
contract input, so passing only the first validator does not establish that its
other exact job, command, or action consumers still agree.

### Integration with later CI gates

When merging this pilot with newer CI workflow changes, keep the adaptive PR
shard detector output, strict plan validation, Linux worker rows, and selected
`build` success requirement alongside the newer selected-consumer result
requirement. The full-tree metadata `contracts` job and the conditional
`consumer-validation` job are separate contracts; preserve both jobs, their
selection conditions, setup, inputs, and failure behavior. The actual roll-up
must check the superseded-head result first, then fail closed when either the
PR-shard build or a selected consumer job is unsuccessful.

The roll-up test fixture keeps the existing selected-shard result cases and
ordinary neural-gate cases, and adds consumer-selection/result cases in a
separate test. Ordinary fixtures explicitly set `PR_SHARDED=false`; shard
fixtures default consumer selections to false and the consumer result to
`skipped`. These are harness defaults only. Do not add a production default
that could hide missing detector output, and do not broaden or weaken the
selected-result predicates.

The workflow contract has two independent OCaml pins: the reviewed
`Plan build matrix` digest and the bootstrap-probe digest. Keep both, preserve
the serial-plan negative mutation at its current command site, and run the
matrix, bootstrap, consumer-split, selected-output, S0 worker/matrix, and
actual-shell roll-up contracts after a workflow merge.

### Cross-OS daily full build

The 6-hourly and `ci-full-build` runs are Linux-only. One scheduled run a day
(the `0 0 * * *` cron, 00:00 UTC), and any manual dispatch with `full_build` and
`cross_os_full`, additionally repeats the same shard indexes on `macos-latest`
and `windows-2025`: 15 shards on each, 45 jobs in all. The shard plan is computed
once, on Linux, and every OS runs the same `-shard-index` values against the same
`build-plan.json`; each entry's label is prefixed with its OS
(`windows-2025 shard-3-of-15`). The macOS and Windows legs use a 300-minute step
ceiling instead of Linux's 150. This is the only per-`main` cross-OS coverage, so a
platform-only regression can take up to a day to surface. Pull requests keep their
Windows leg. They get a macOS leg only when the `build-macos-os-suites` registry gate
selects the macOS-only suites (`needs_macos` in the `Plan build matrix` step); per-change
macOS build legs are no longer run on pull requests (#22552).

## Scaling Notes

- Start with 4-5 shards.
- Keep `fail-fast: false` so independent shards reveal multiple failures.
- Preserve a scheduled/manual full build path, but run it through shards.
- Keep per-runner cleanup as defense in depth; sharding is the real capacity
  fix.
- Historical durations now drive assignment (v2). Artifact exchange between
  shards could remove the remaining duplicate prerequisite work.

## Conformance

The shared fixtures require deterministic assignment, exactly one direct
assignment per scheduled package, prerequisite closure, shard-local toolchain
calculation, stable indexes, and explicit invalid-count/index errors. A port
that can read a plan but ignores its `shards` field is not conforming.
