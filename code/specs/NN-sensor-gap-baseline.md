# NN — carry-forward and observed neighbor-change baseline

## Purpose and boundary

This package compares two deterministic estimates for masked T4 values using
only caller-supplied `sensor_gap_task` records. It is a dashboard estimate, not
a measurement or a heating/safety control. It does not train a model, read
data, or claim real-building quality.

## Public comparison contract

`sensor_gap_baseline.compare_baselines(example, *, series_id,
gap_start_step, assignment, anchor)` accepts one `MaskedExample`, its bounded
series identity and first masked step, the explicit `SplitAssignment` that
contains the whole gap, and the observed `SensorRow` at the last observed T4
anchor. It returns one immutable `BaselineReport` with one immutable
`StepEstimate` per masked step, separate `MethodSummary` values, and a paired
summary. Public records and functions are exported from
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

`assignment.series_id`, `anchor.series_id`, and `series_id` must agree;
`example.split` must equal `assignment.group`; the full half-open gap
`[gap_start_step, gap_start_step + example.gap_steps)` must lie inside the
assignment and meet its purged-start minimum. `gap_start_step` and all indexes
are strict integers (booleans are rejected). For every feature at offset `i`,
the anchor index is exactly
`gap_start_step + i - features[i].elapsed_steps`. Each elapsed value must be
present and positive, and all offsets must resolve to `anchor.step`. The
anchor's observed `T4` must equal `features[i].preceding_t4_c` at every step.
Any identity, split, index, missing-context, or value mismatch is rejected.
This metadata and value consistency check binds the inputs; it is not proof of
provenance or authenticity. Malformed records that bypass parent dataclass
validation are rejected at this API boundary.

## Estimates and accounting

For each masked step, carry-forward predicts the observed anchor T4 value.
For the neighbor-change estimate, use exactly the seven indoor temperature
neighbors `T1,T2,T3,T5,T7,T8,T9`. A neighbor contributes only when both its
anchor-row value and its current-step feature value are present. Its change is
current minus anchor. If at least one change exists, add the median of those
changes (using `rank_statistics.median`) to anchor T4. The median is the usual
middle value for odd counts and midpoint of the central pair for even counts.

If anchor T4 is missing, both methods abstain for that step. If anchor T4 is
present but no temperature neighbor is common and available, carry-forward
still predicts; the neighbor-change method returns that same prediction and
marks a fallback. It never abstains solely because neighbors are absent. Each
step reports each prediction or abstention and whether the neighbor estimate
used a fallback. Each method summary reports eligible prediction count,
abstention count, fallback count, and MAE over only steps with both a prediction
and an available target. A missing target remains unscorable and is never
filled. The paired summary reports MAE difference (neighbor-change MAE minus
carry-forward MAE) over the intersection of steps with both labels and both
predictions; it is unavailable when that intersection is empty. Counts expose
coverage and fallback explicitly, including when a score is unavailable.

The comparison uses no final gap duration as an input to either estimate,
masked T4 or RH_4, future endpoint, latent factor, seed, or simulator parameter.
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
Checks also cover absent anchor T4, absent and non-common neighbors, missing
labels, future and masked-target mutation invariance, and equal estimates on
the common prefix for gaps 3, 12, and 36. Positive controls show that changing
an available current neighbor or the observed anchor changes the corresponding
estimate. These checks establish behavior for supplied records only, not the
truth or provenance of caller data.
