# Changelog

## 0.1.0

- Initial TypeScript (`Float64Array`) port of DAW01 (`@coding-adventures/daw-envelope-lfo`).
- Implemented `EnvelopeLfoError` subclasses, `DahdsrEnvelope`, `MsegEnvelope`, `LfoEngine` (with deterministic `SplitMix64`), `OnePoleSmoother`, `LinearRampSmoother`, and `ModulationMatrix`.
- Added unit tests, `hostile_inputs.test.ts`, and `pbt.test.ts` powered by `@coding-adventures/test-bootstrap`.
- Enforced VER15 / Zero-CVE guarantees: pure empty `required_capabilities.json`, zero runtime dependencies, zero regexes, zero recursion, `Float64Array` and alias validation, and raw-bound checking before FTZ flushing.
