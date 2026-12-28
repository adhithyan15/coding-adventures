# Sensor gap baseline

This package specifies two per-gap estimates over caller-supplied
`sensor_gap_task` records: carry-forward from the preceding observed T4, and
that value adjusted by the median change among common observed indoor
temperature neighbors. Predictions and label scoring are separate; this is a
dashboard estimate, not a measurement or safety control.

The public API is `sensor_gap_baseline.compare_baselines`. Supply the task's
masked features, label tuple, split assignment, and the observed row at the
derived anchor. The returned report contains per-step estimates, separate
method summaries, and a paired MAE difference over jointly scorable labels.

## Feature projection and scaling

`project_gap` turns the same validated masked gap into eight row-aligned
features: preceding T4, elapsed steps, median temperature and humidity changes,
T5/T3/RH_5 changes, and unscaled temperature-change MAD. Only observed
indoor-neighbor values shared with the optional anchor contribute to changes.
Without an anchor, the context fields remain and the six change fields are
zero; without pre-gap T4 context, the rows abstain as `None`.

`fit_scaler` accepts only `ProjectedGap` records marked `train`. It fits
population means and standard deviations, using scale one for constant
columns. The fixed scaler returns `ScaledGap` records from `transform`;
normalized values have a separate domain and may be negative. An all-abstention
fit, malformed public record, non-training input, or oversized collection is
rejected. The split marker is caller supplied and does not attest to dataset
provenance.

```python
from sensor_gap_baseline import fit_scaler, project_gap, transform

training = project_gap(
    example,
    series_id="office-a",
    gap_start_step=100,
    assignment=assignment,
    anchor=anchor,
)
scaler = fit_scaler((training,))
scaled_training = transform(training, scaler)
```

Projection and scaling use bounded in-memory values. They do not train a model,
load data, or access external services.

```python
from sensor_gap_baseline import compare_baselines
from sensor_gap_task import MaskedExample, ModelFeatures, SensorRow, SplitAssignment

features = tuple(
    ModelFeatures((21.0,) * 7 + (None,) * 7, 20.0, 3 + offset)
    for offset in range(3)
)
example = MaskedExample(
    features, (21.0, 22.0, 23.0), (True, True, True), ("T4", "RH_4"), "train", 3
)
assignment = SplitAssignment("office-a", "train", 0, 200, 36, 197)
anchor = SensorRow(
    "office-a", 97, (21.0, 21.0, 21.0, 20.0, 21.0, 21.0, 21.0, 21.0, 21.0),
    (None,) * 9,
)
report = compare_baselines(
    example,
    series_id="office-a",
    gap_start_step=100,
    assignment=assignment,
    anchor=anchor,
)
```

The comparison performs no training, data loading, or external I/O. Its full
contract is in [`NN-sensor-gap-baseline.md`](../../../specs/NN-sensor-gap-baseline.md).

## Build platforms

The Linux `BUILD` and Windows `BUILD_windows` create their own Python 3.12
virtual environments, install pytest, coverage and Ruff, and run the same
pytest suite with a 95% branch coverage threshold plus Ruff checks. The Windows
recipe uses `cmd.exe`, semicolon-separated relative source paths for all five
first-party dependencies, and `.venv\Scripts\python.exe`. Windows execution
is only confirmed by the hosted Windows build; a local metadata audit does not
claim platform execution.
