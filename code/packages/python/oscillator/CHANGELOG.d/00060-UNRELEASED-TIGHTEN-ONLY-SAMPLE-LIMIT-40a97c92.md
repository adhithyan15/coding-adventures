## Unreleased — tighten-only sample limit

### Changed

- `SampleBuffer` and `sample_count_for_duration()` take an optional keyword `max_samples` that can only tighten `MAX_SAMPLES`; tests use it instead of assigning the module constant (CI-S16, #22857).

