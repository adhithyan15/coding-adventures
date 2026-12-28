# Strict positive-only reader selection contracts

Publish the selection correction for issue23847 as a pure stdlib core, separate
from numerical inference and all host-file/checkpoint adapters.

Inputs are bounded immutable, population-aligned per-note strict joint counts,
with explicit scenario groups and strata. Require unique IDs and unchanged gold
population identity. Keep all original non-target overall-F1 checks AND measure
positive-only F1 independently: fewer false positives on negative notes must
not hide a positive regression. Negative rates must separately remain within
one percentage point of parent, with matching nonempty populations.

For the U1 policy require original/lower/upper/mixed fresh strata, at least128
negative notes in each, uppercase F1 gain >=20 percentage points and uppercase
within5 points of candidate lowercase F1. Selection requires complete unique
training coverage. Group paired upper-case positive observations by underlying
meaning, never by case variant. Require >=128 groups and a lower95% bound above0
from1,000 explicitly supplied resampling draws. Bound and validate each draw.
Use deterministic linear-interpolation quantiles, with no ambient RNG.

The core cannot read TEST, choose a fallback after TEST, load files, train or
promote. Callers must bind counts to verified sources/model checkpoints and
perform DEV-only selection before a separate final evaluator. Synthetic evidence
and the zero general-grammar/100%-negative-parent limitations remain explicit.
Do not mutate the running frozen U1 selector; its pointer remains provisional
until the separately qualified strict DEV selection path verifies it.

Tests must prove the simultaneous negative-gain/positive-loss counterexample
fails, real improvement passes, missing/mismatched/empty populations fail, and
invalid counts, resampling indices, insufficient groups and incomplete coverage
cannot create eligibility. No numerical or new runtime dependencies.
