# Changelog

## 0.1.0

- Initial TypeScript (`Float64Array`) port of DAW05 (`@coding-adventures/daw-eq-dynamics`).
- Added `EqDynamicsError` hierarchy (`NonFiniteInputError`, `OutOfRangeError`, `ZeroDivisionError`, `ZeroDimensionError`, `LimitExceededError`, `CheckedOverflowError`, `UnstableFilterError`, `ShapeMismatchError`, `NonFiniteOutputError`, `InvalidInputError`), `safeFormatValue`, FTZ denormal flushing (`1.0e-30`), overflow-safe `ScaledPower` / `ScaledSqAccum`, and `measureTruePeak`.
- Added `ParametricEq` (`MAX_EQ_BANDS = 8`, `ZdfSvf` and `BiquadDf2t`, Jury + pole-radius stability verification).
- Added `Compressor` (`DetectionMode.Peak` / `DetectionMode.Rms`, C1-continuous soft knee, bounded lookahead `<= 50 ms`, external sidechain).
- Added `LookaheadLimiter` (O(1) `RingDeque` monotonic sliding-window minimum, 4x polyphase true-peak, closed-form safety clamp `post.truePeak <= ceilingLinear + 1e-9`).
- Added `NoiseGate` (`GateState` state machine, hysteresis, hold, downward expansion floor, external sidechain).
- Added `LoudnessMeter` (ITU-R BS.1770-4 K-weighting at 48 kHz + bilinear prewarp for `[8000, 384000] Hz`, 400 ms momentary, 3 s short-term, O(1)-memory integrated gated LUFS, cumulative RMS, 4x polyphase true-peak).
- Added unit tests, hostile-input security regression tests (CWE-20/190/369/400/674/681/1321/1333, `Float64Array` aliasing, pre-FTZ bounds), and `@coding-adventures/test-bootstrap` property-based & fuzzing tests (`>= 95%` line coverage).
