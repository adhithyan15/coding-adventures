## [Unreleased] - Inject the jitter source

- `InstrumentSignal` takes an init-only `jitter_factory` (seed -> `JitterSource`). The default is still `SplitMix64`, so seeded output is unchanged.
- Tests inject a fixed-draw source and no longer patch `SplitMix64` (CI-S16, #22857).
- `jitter_factory` is a real keyword-only field (not init-only), so `dataclasses.replace` keeps it and it takes part in equality.
- CWE-20: each jitter draw must be a finite number in [-1, 1], else `ValueError`. The `amplitude_jitter` / `harmonic_jitter overflows` errors could no longer occur and are removed.

