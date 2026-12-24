# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD05` (`@coding-adventures/audio-mastering-fx`).
- Implemented `error.ts` with all `AUD05` resource bounds, `MasteringError` fail-closed taxonomy, `WeakSet`-authenticated `WorkBudget` enforcing `limit <= MAX_WORK_BUDGET` and zeroing on exhaustion, Jury stability + exact pole radius verification (`verifyBiquadPoles`, `finalizeBiquad`), `BiquadState`, FTZ canonicalization (`1.0e-30`), prototype-pollution guards (`assertPlainRecord`, `readOwnProp`, `isRealFloat64Array`), single-snapshot getter TOCTOU protection (`reads === 1`), atomic in-place writeback with rollback, and all 10 `audio-mastering-fx.warrant` exact-domain validators.
- Implemented self-contained iterative radix-2 `rfftScalar` / `irfftScalar` on `Float64Array` in `fft.ts` with `WorkBudget` charging and zero recursion.
- Implemented 4-band LR4 `MultibandCompressor` and 4x polyphase true-peak `LookaheadLimiter` (`measureTruePeak`) in `multiband.ts`.
- Implemented 31-band ISO `GraphicEq`, `MatchEq` (`SpectralProfile`), `ParametricEq` (`EqBand`, `EqBandType`, `EqTopology`), and `LinearPhaseEq` in `graphic_eq.ts`.
- Implemented `MidSideImager` (`encodeMidSide`, `decodeMidSide`) and `AutoDuck` in `stereo_duck.ts`.
- Implemented uniformly partitioned FFT overlap-save `ConvolutionReverb` in `convolver.ts`.
- Implemented 16/24-bit `DitherProcessor` (`NONE`, `TPDF`, `NOISE_SHAPED`) with `BigInt` SplitMix64 PRNG in `dither.ts`.
- Added byte-identical `audio-mastering-fx.warrant`, `required_capabilities.json` (`capabilities: []`), `tests/test_unit.ts`, `tests/test_hostile_inputs.ts`, and `tests/test_pbt.ts` (`@coding-adventures/test-bootstrap`).
