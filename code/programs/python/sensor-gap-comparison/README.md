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

## Canonical artifact wire slice

The pure `sensor_gap_comparison.artifact` API currently provides a bounded
canonical JSON wire seam for package-owned documents. `encode_artifact`
produces sorted compact UTF-8 bytes; `read_artifact` checks the 32 KiB cap,
bounded JSON shape, canonical byte spelling, and an independently supplied
SHA-256 digest. The owned synthetic tests exercise byte determinism and the
exact size boundary.

`validate_checkpoint_triplet` checks the standalone step-0/128/256 tanh4
checkpoint documents and returns immutable records containing each step,
digest, and canonical document bytes. It compares each document digest to
both the slot digest and the caller's separate expected digest tuple. It does
not instantiate or run a model.
The field contract is recorded in the [checkpoint artifact
specification](../../../specs/NN-sensor-gap-artifact.md#tanh4-checkpoint-triplet-v1).

`read_validated_artifact` first verifies the canonical envelope bytes against
the caller's expected SHA-256, then checks the exact v1 field schema, pinned
UCI attribution metadata, model identity, frozen scaler, and one explicit
owned synthetic development projection input. It returns immutable envelope
bytes and validated checkpoint records. The development input is supplied
independently; readback never falls back to a comparison report example or
test-role values.

`export_artifact` accepts immutable candidate attempts, validation-only score
records, frozen arm scalers, an explicit strongest-simple validation lock, an
independent label-free development input, and caller-supplied source, wheel,
and dataset provenance metadata. It applies the existing validation family
eligibility and tie ordering, exports the selected arm's seed-7 checkpoint
even when that specimen loses, and returns benchmark-only when no fixed-seed
family qualifies. It performs no training, refitting, projection, model
execution, or scoring; successful output passes the same whole-envelope
readback API.

`artifact_snapshot.snapshot_export_state` projects caller-held development
and validation values into that export state. It screens every score split
before reading metric fields, rejects non-validation roles, and reuses the
existing three-seed pooling and lock helpers for the simple baseline. It keeps
the original tanh4 attempt, score, scaler, example, and metadata objects. This
projection does not attest that the supplied values came from the same run;
it does no training, refitting, model execution, prediction, or scoring.

`run_uci374_development_artifact_v1` is a separate development-only producer
for three caller-supplied owned train/validation gap tuples. It validates the
fixed nine-gap role and shape contract before collaborators, assembles the
mixed arm from real block 0, synthetic block 1, and real block 2, then shares
the existing train/validation phase exactly once. It returns the resulting
artifact state before any held-out path. Its ownership prefixes are caller
claims; it does not load a UCI profile, consume a comparison report, or attest
that the values share provenance.

`prepare_uci374_development_gap_v1` prepares one owned synthetic gap from a
zero-based row tuple ending exactly at the gap boundary. It accepts only
`train` or `validation`, builds a separate assignment with the standard
36-step purge, and delegates masking, label scrubbing, projection, anchor
selection, and simple baselines to the existing gap path. The owned ID prefix
is a caller claim; this API does not load or generate a series or attest its
origin.

The pure exporter does not consume `UciComparisonReport` and does not attest
source or wheel hashes. `replay_artifact` verifies the independent envelope
digest, reconstructs only the stored owned label-free example, projects and
normalizes it with the stored scaler, restores step 256, and adds the
preceding T4 anchor back to the three residual predictions. It returns the
ordered three row keys, residuals, and reconstructed temperatures without
training, refitting, or scoring.

Host binding, actual source/wheel authorization, installed command/offline
wheel consumer integration, and product verification against an original
in-memory specimen remain pending. The pure artifact API does not read
`UciComparisonReport.example` or any report test-role values. This package
change does not complete issue #23808.
