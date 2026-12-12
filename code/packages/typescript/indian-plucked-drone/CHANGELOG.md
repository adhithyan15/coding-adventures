# Changelog

All notable changes to `@coding-adventures/indian-plucked-drone` will be documented in this file.

## 0.1.0

- Initial TypeScript (`Float64Array`) port of `IND02` (`@coding-adventures/indian-plucked-drone`).
- Added `IndianInstrumentError` hierarchy (`NonFiniteInputError`, `OutOfRangeError`, `ZeroDivisionError`, `LimitExceededError`, `EmptyInputError`, `LengthMismatchError`, `NonFiniteOutputError`, `InvalidInputError`), `safeText` / `safeFormatValue`, `SplitMix64`, and FTZ denormal flushing (`SUBNORMAL_THRESHOLD = 1.0e-30`).
- Added passive curved *jawari* bridge nonlinearity (`JawariBridge`) with orthogonal envelope-driven dispersion and *jiva* cotton-thread grazing buzz (`|R_jawari| <= 1.0`).
- Added continuous fractional-delay digital waveguide (`PluckedString`) supporting click-free *meend* bends up to `+700` cents without fret-step artifacts.
- Added sympathetic *taraf* string bank (`TarafBank`, `MAX_TARAF_STRINGS = 16`) coupled passively via bridge admittance `|k| < 1.0`.
- Added `TanpuraSynth`, `SitarSynth`, `SarodSynth`, `VeenaSynth` (Rudra & Saraswati), `SantoorSynth`, and `ModalBodyResonator` (`MAX_MODES = 32`).
- Hardened with ES2022 `#private` encapsulation, CWE-1321 `readOwn` guards, genuine `Float64Array` aliasing checks, pre-FTZ bounds checks, unit tests, hostile-input security regression tests, and `@coding-adventures/test-bootstrap` property-based & fuzzing tests (`>= 95%` line coverage).
