## Unreleased — tighten-only limit keywords

### Changed

- `ZeroOrderHoldDACSignal` takes optional keyword `max_samples` and `max_sample_rate_hz` that can only tighten the built-in caps (CI-S16, #22857).

