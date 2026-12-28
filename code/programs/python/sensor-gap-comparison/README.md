# Sensor gap comparison

This package compares fixed sensor gap estimates using the repository's native
`neural_framework.DenseNetwork`. It offers a synthetic CPU panel through
`run_panel` and an in-memory UCI 374 comparison through
`run_uci374_comparison_v1`. Both paths use explicit loaders, projectors,
candidate factories, and scorers. The package has no default service container
and does no file, network, clock, or environment access.

## Fixed UCI comparison

The task fixtures are newly generated, synthetic coupled-room examples. They
do not model a verified real building. Manifest and source IDs are reproducible
caller/simulator identities, not external provenance attestations. Real data,
HF publication, empirical quality, host latency, RSS, and source or platform
proof remain outside this package.

## Build platforms

The package has a Linux `BUILD` recipe and a Windows `BUILD_windows` recipe.
Both select Python 3.12, create a package-local virtual environment, install the
same development tools, run pytest with a 95% branch coverage threshold, and
run Ruff. The Windows recipe uses `cmd.exe` syntax and `.venv\Scripts\python.exe`.
Windows execution itself was not available in the authoring environment, so a
passing local metadata audit does not claim that the Windows commands were run.

The UCI entry point accepts the caller's bytes for the verified
`energydata_complete.csv` member. The loader checks the complete member's
length, digest, header, rows, values, and timestamp sequence before returning
its first 8,640 indoor rows. Attribution, CC BY 4.0, source identity, and the
`UNKNOWN` timezone stay in the result. The package stores no copy of the source
member.

The comparison masks T4 and RH_4 and uses eight observed features: preceding
T4, elapsed steps, median temperature change, median humidity change, T5
change, T3 change, RH_5 change, and temperature-change median absolute
deviation. Every arm fits its own population scaler on 153 training residual
rows. The model predicts `T4 - preceding_T4`; inference adds the observed
anchor back to reconstruct T4.

The three fixed arms use real training blocks R0/R1/R2, synthetic training
series S0/S1/S2, or the mixed R0/S1/R2 block substitution. Each arm trains
native linear 8→1 and tanh4 8→4→1 candidates with seeds 7, 17, and 27. The
existing `train_candidate` operation owns the fixed 256-update schedule. Only
its step-0, step-128, and step-256 data-only checkpoints are retained and
replayed.

Validation scores lock one common simple control or eligible arm-specific
linear model and the preferred tanh4 arm before the runner constructs test
gaps. The test roster contains that simple lock and each eligible tanh4 arm.
Every reported seed score uses the same ordered 153 real test keys. Per-seed
and per-horizon nearest-rank tails and paired differences remain separate.

The cited dataset is one house with artificial gaps. These results do not
establish performance on other buildings, real sensor failures, field
readiness, causal effects, novelty, or release rights for model weights. Reuse
of these test periods is exploratory.

## Paired development diagnostic

`sensor_gap_comparison.cases.diagnose_development` accepts precomputed signed
errors from owned fixtures or a trusted admission step. Each
`DevelopmentError(role, seed, key, error_c)` ties prediction minus target
to an exact v1 development key. Pass the separately ordered candidate and
simple tuples with the locked simple method, its arm for linear, and any
failed candidate seeds. The diagnostic reports coverage, signed bias, MAE,
nearest-rank p95 and paired absolute-error excess separately by role and
horizon. Complete validation horizons are ranked by excess, then by shorter
horizon. Missing inputs, failed seeds and nonpositive excess remain valid
outcomes with no selected horizon.

This path operates on admitted errors only. The v1 held-out profile is
outside the diagnostic input contract.

`sensor_gap_comparison.replay_inputs.admit_replay_inputs` validates the
separate, bounded replay records required upstream of the diagnostic. It
matches an asserted train/validation prefix identity and the minimal
step-256 checkpoint, scaler and inherited-lock identities against
independently supplied trusted pins. It checks the fixed roster, canonical
checkpoint data and the train-fitted scaler contract.

`sensor_gap_comparison.development_projection.project_verified_development_prefix`
accepts exactly 6,912 indoor rows and an independently trusted digest for
the typed prefix. It checks the complete prefix before applying the existing
mask and projection to the 18 train and validation windows. It returns
label-free features, observed anchor steps and separately keyed T4 labels.
The source is documented by the UCI 374 indoor loader, with Candanedo (2017)
attribution, DOI 10.24432/C5VC8G, CC BY 4.0 and UNKNOWN timezone. Projection
does not read the original member or the excluded suffix.

`sensor_gap_comparison.development_replay.replay_development_prefix` joins
these boundaries before performing in-memory native inference with the fixed
step-256 checkpoints. It applies each model's inherited scaler and compares
each reconstructed T4 against its separately keyed label. It returns the
paired diagnostic and compact per-model coverage and error summaries.
Failed numeric lanes cannot qualify a horizon. No model fitting occurs.

Owned fixtures verify this replay path. The caller owns trust in the
prefix and pins. Real-source loading and installed replay remain subsequent
steps.

`sensor_gap_comparison.stress_recipes.produce_paired_stress_recipe` checks
development coverage and ranking, then emits a canonical recipe and SHA-256
for one train pair and two validation pairs. Each pair consists of an
unchanged generator control and a single T5 pulse at the selected horizon's
gap start. The selected training bias determines the pulse sign. The
recipe declares each group's role, fixed seed, offsets, event parameters
and generator-produced source identities. Recreate a member with those
fields in `GeneratorConfig`, call `generate_fixture`, and compare its
source identity. The recipe omits observations. Ineligible valid
diagnostics produce no recipe. Production provenance, publication and
downstream training remain separate.

## Calling with explicit collaborators

The caller assembles adapters and supplies verified bytes. This example keeps
filesystem access at the call site; the reusable runner receives only bytes.

```python
from sensor_gap_baseline import fit_scaler, project_gap, transform
from sensor_gap_comparison import (
    create_native_candidate,
    run_uci374_comparison_v1,
    score_errors,
)


class Projector:
    def project_gap(self, example, *, series_id, gap_start_step, assignment, anchor):
        return project_gap(
            example,
            series_id=series_id,
            gap_start_step=gap_start_step,
            assignment=assignment,
            anchor=anchor,
        )

    def fit_scaler(self, gaps):
        return fit_scaler(gaps)

    def transform(self, gap, scaler):
        return transform(gap, scaler)


class CandidateFactory:
    def create(self, plan, seed):
        return create_native_candidate(plan, seed)


class Scorer:
    def score(self, request):
        return score_errors(request)


report = run_uci374_comparison_v1(
    caller_supplied_member_bytes,
    projector=Projector(),
    candidate_factory=CandidateFactory(),
    scorer=Scorer(),
)
print(report.locked_simple_family, report.locked_tanh4_arm)
```

The result is immutable and keeps source attribution, arm source IDs and
scalers, every candidate attempt and checkpoint digest, validation locks,
per-seed test scores, horizon tails, paired differences, and one fixed
reconstruction trace. No training history or raw member bytes are retained.
