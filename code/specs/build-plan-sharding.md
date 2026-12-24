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
Windows and, when the macOS-only suites gate selects it, macOS legs also keep
their existing unsharded affected-package plans; at most three extra Linux rows
are added, so the matrix has at most five rows while those legs remain enabled.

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
OCaml/toolchain setup rules remain unchanged. The unsharded Windows PR row
remains on `windows-2025` with `sharded: false`, `pr_shard: false`, and
`shard_index: -1`. Repository metadata validation pins these matrix fields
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
coverage; repeated global validation, and splitting macOS or Windows PR builds,
are separate work.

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

### Scheduled full builds: one concurrency group each

The daily cross-OS run (next section) and the 6-hourly Linux run are in
**different workflow concurrency groups**. Both run on `main`, where
`cancel-in-progress` is false, and GitHub keeps only the newest *pending* run
per group and cancels older pending ones. While they shared one group, a
cross-OS run that waited most of a day for macOS arm64 runners held the group,
so each 6-hourly Linux run queued behind it and was then cancelled by the next
one. No scheduled Linux full build finished after 2026-12-21 (tracking issue
#22497). The Linux safety net must never wait on macOS capacity.

| Event | Group suffix (after `CI-<ref>-`) | `cancel-in-progress` |
|---|---|---|
| `schedule`, cron `0 0 * * *` (daily cross-OS) | `schedule-cross-os` | false (main) |
| `schedule`, any other cron (6-hourly Linux) | `schedule-linux` | false (main) |
| `workflow_dispatch` | `dispatch` | `ref != main` |
| `push`, `pull_request` | `head` | `ref != main` |

The group selects the cross-OS queue with the **same literal comparison** that
`detect-main` uses to set `cross_os_full`: `github.event.schedule` (the cron
string of the scheduled event) equal to `0 0 * * *`. The `on.schedule` entry,
the group expression and `detect-main` must name the same string, and
`code/scripts/tests/test_ci_schedule_concurrency.py` fails if they drift apart,
if the two schedules resolve to one group, or if the push, pull-request or
dispatch groups change. If a scheduled event ever arrives without a cron string,
both checks fall through to the Linux-only path, so the group and the build
still agree.

A manual dispatch with `cross_os_full` stays in the `dispatch` group, unchanged.

A stuck cross-OS run is bounded only by GitHub itself: `timeout-minutes` starts
when a job gets a runner, so it does not limit time spent queued. Inside its own
group a stalled cross-OS run still delays the next day's cross-OS run, but at
most one waits: a newer pending run replaces an older pending one.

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
