# Sensor gap baseline

This package specifies two per-gap estimates over caller-supplied
`sensor_gap_task` records: carry-forward from the preceding observed T4, and
that value adjusted by the median change among common observed indoor
temperature neighbors. Predictions and label scoring are separate; this is a
dashboard estimate, not a measurement or safety control.

The public API is `sensor_gap_baseline.compare_baselines`. Its contract is in
[`NN-sensor-gap-baseline.md`](../../../specs/NN-sensor-gap-baseline.md).
