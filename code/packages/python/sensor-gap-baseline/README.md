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
