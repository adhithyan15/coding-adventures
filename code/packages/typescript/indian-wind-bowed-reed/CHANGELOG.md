# Changelog

## 0.1.0

- Initial TypeScript (`Float64Array`) port of IND03 (`@coding-adventures/indian-wind-bowed-reed`) with full parity to Rust `indian-wind-bowed-reed`.
- Added `InstrumentError` hierarchy (`NonFiniteInputError`, `SubnormalInputError`, `ZeroDivisionError`, `OutOfRangeError`, `LimitExceededError`, `InvalidVoiceIndexError`, `InvalidConfigurationError`, `NonFiniteOutputError`, `InvalidInputError`, `ShapeMismatchError`), `safeText` / `safeFormatValue`, FTZ denormal flushing (`1.0e-30`), and genuine `Float64Array` validation.
- Added shared waveguide and expression primitives (`SplitMix64`, `WaveguideDelay`, `OnePoleLoss`, `DcBlocker`, `FormantFilter`, `FormantBank`, `PitchExpression`).
- Added `Bansuri`, `Shehnai`, `Harmonium` (`TuningSystem.Shruti22` / `TuningSystem.TwelveTet`, `ReedBankMode`, `MAX_VOICES = 32`, `MAX_DRONE_STOPS = 4`), and `Sarangi` (`MAX_MAIN_STRINGS = 3`, `MAX_TARAF_STRINGS = 36`, passive Householder scattering bridge).
- Added unit tests, Zero-CVE hostile-input tests (`CWE-20/119/190/369/400/674/1321/1333`, `#private` encapsulation, `safeText`, prototype-spoofed buffers, warrant parsing), and `@coding-adventures/test-bootstrap` property-based & fuzzing tests (`>= 95%` line coverage).
