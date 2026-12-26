## [Unreleased] - Inject the jitter source

- `InstrumentSignal` takes an init-only `jitter_factory` (seed -> `JitterSource`). The default is still `SplitMix64`, so seeded output is unchanged.
- Tests inject a fixed-draw source and no longer patch `SplitMix64` (CI-S16, #22857).

