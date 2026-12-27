# NN — carry-forward and observed neighbor-change baseline

## Purpose and boundary

This package compares two deterministic estimates for masked T4 values using
only caller-supplied `sensor_gap_task` records. It is a dashboard estimate, not
a measurement or a heating/safety control. It does not train a model, read
data, or claim real-building quality.

## Public comparison contract

`sensor_gap_baseline.compare_baselines(example, *, series_id,
gap_start_step, assignment, anchor=None)` accepts one `MaskedExample`, its
bounded series identity and first masked step, the explicit `SplitAssignment`
that contains the whole gap, and an optional observed `SensorRow` at the
last-observed-T4 anchor. It returns one immutable `BaselineReport` with one
immutable `StepEstimate` per masked step, separate `MethodSummary` values, and
a paired summary. Public records and functions are exported from
`sensor_gap_baseline`.

`StepEstimate` stores `step`, carry-forward prediction, neighbor-change
prediction, and a neighbor-fallback boolean; the two predictions are finite
floats or `None`. `MethodSummary` stores prediction count, scorable count,
abstention count, fallback count, and finite MAE or `None`. Prediction count
counts non-`None` predictions; scorable count counts available labels with a
prediction; abstention count counts `None` predictions, including steps whose
label is unavailable. Fallback count counts neighbor-change carry-forward
fallbacks. `BaselineReport`
stores a tuple of step estimates, carry-forward and neighbor-change summaries,
and paired count and finite MAE difference or `None`. Counts are nonnegative
integers; paired count is bounded by gap length. The report contains no raw
sensor rows or hidden targets.

`series_id` must be a bounded ASCII identifier of 1–64 letters, digits,
periods, underscores, or hyphens. `assignment.series_id` must equal that
external `series_id`; if supplied, `anchor.series_id` must equal both.
`example.split` must equal `assignment.group`. The supplied assignment must
have canonical `valid_gap_start_min = first_step + 36` and
`valid_gap_start_max = stop_step - 3`; forged bounds are rejected. The full
half-open gap must lie inside the assignment, start at or after the canonical
minimum, and end no later than its half-open stop. Assignment and gap indexes
are strict integers (booleans are rejected), nonnegative, and at most the task
manifest's `max_rows` bound of 10,000.

All feature context fields must be either wholly absent or wholly present and
consistent across the gap. No-context features have both
`preceding_t4_c=None` and `elapsed_steps=None`; they require `anchor=None`, and
both methods abstain. Mixed or half-present context is rejected. With context,
all preceding T4 values must be the same finite value. For each feature offset
`i`, `a = gap_start_step + i - elapsed_steps` must resolve to one index; the
elapsed values therefore advance with `i`. The single derived anchor index
must be in `[max(assignment.first_step, gap_start_step - 36),
gap_start_step - 1]`. A supplied anchor must have matching series id and index,
and a present T4 equal to the common preceding T4; an inconsistent row or a
row with missing T4 is rejected. If context exists but `anchor=None`, the
preceding T4 still supports carry-forward; neighbor-change uses carry-forward
and marks fallback at every step. These metadata and value checks bind inputs;
they do not prove provenance or authenticity. Malformed records that bypass
parent dataclass validation are rejected at this API boundary.

## Estimates and accounting

For each masked step with context, carry-forward predicts the common preceding
T4 value, whether or not its anchor row is supplied. With no context it
abstains.
For the neighbor-change estimate, use exactly the seven indoor temperature
neighbors `T1,T2,T3,T5,T7,T8,T9`. Their feature positions are the first seven
of the ordered 14 neighbors. A neighbor contributes only when both its
anchor-row value and its current-step feature value are present. Its change is
current minus anchor. If at least one change exists, add the median of those
changes (using `rank_statistics.median`) to preceding T4. The median is the
usual middle value for odd counts and midpoint of the central pair for even
counts. Input temperature values and targets are finite non-boolean numbers in
[-50, 60] C; humidity values are finite non-boolean numbers in [0, 100] percent.
Predictions are the unclamped formula outputs and must be finite, but can be
outside sensor input ranges.

If context is absent, both methods abstain and neither marks fallback. With
context but no supplied anchor, or when no temperature neighbor is common and
available, carry-forward still predicts; neighbor-change returns the same
prediction and marks fallback. It never abstains solely because neighbors are
absent. Carry-forward fallback count is always zero. Each
step reports each prediction or abstention and whether the neighbor estimate
used a fallback. Each method summary reports prediction count, scorable count,
abstention count, fallback count, and MAE over only steps with both a
prediction and an available target. The boolean label-availability flag must
agree with a present finite target; a missing target is unavailable and never
filled. The
paired summary reports MAE difference (neighbor-change MAE minus carry-forward
MAE) over the intersection of steps with available labels and both
predictions; it is unavailable when that intersection is empty. Counts expose
coverage and fallback explicitly, including when a score is unavailable.

Prediction calculation is a private path that receives feature/context data
only; scoring is a separate path that receives predictions and labels. Neither
predictor consumes targets. The comparison uses no final gap duration as an
input to either estimate, masked T4 or RH_4, future endpoint, latent factor,
seed, or simulator parameter.
Changing masked targets or values after the gap cannot change estimates or
coverage; available labels may change scores only. For equal same-prefix
features and anchor context, 3/12/36-step gaps have equal estimates and
coverage on their common prefix. Scores remain per-gap and are not pooled
across examples.

## Bounds and validation

Inputs are immutable tuples supplied in memory. The gap length must be one of
the task manifest's `[3, 12, 36]`; the example arrays must agree with it and
all three arrays must have exact length. Reject non-finite numeric values,
wrong-shaped or malformed bypassed records, non-boolean label flags, invalid
split/index bounds, and non-finite derived predictions or errors. Use strict
integers, rejecting booleans. A call retains no history and returns at most 36
step estimates. It performs no filesystem, network, clock, randomness, or
global-state access. The package declares zero host capabilities.

## Verification boundary

Independent examples calculate odd and even neighbor medians by hand and
check separate method predictions, fallback, abstention, and paired scoring.
An anchor at `s-3` with feature elapsed steps reflecting that anchor is
accepted; a supplied `s-1` row is rejected even when its values look plausible.
Checks also cover canonical no-context abstention, context with no anchor
fallback, malformed mixed context, absent and non-common neighbors, missing
labels, unit bounds, future and masked-target mutation invariance, and equal
estimates on the common prefix for gaps 3, 12, and 36. Positive controls show
that changing an available current neighbor or the observed anchor changes the
corresponding estimate. These checks establish behavior for supplied records
only, not the truth or provenance of caller data.

## Build portability

The Python package build has a dedicated Windows front. It creates a Python
3.12 virtual environment, installs its own pytest, coverage and Ruff tools, and
runs the same 95% branch-coverage test suite and Ruff checks as the Linux
BUILD. The Windows recipe sets a semicolon-separated relative PYTHONPATH for
this package, sensor-gap-task, csv-parser, rank-statistics, and test-bootstrap
using cmd.exe syntax and the venv's Scripts\\python.exe. Windows execution is
must be verified by a successful exact-head hosted Windows build; the
repaired recipes are currently unexecuted/pending.
