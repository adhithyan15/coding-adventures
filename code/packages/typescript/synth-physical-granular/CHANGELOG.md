# Changelog

All notable changes to `@coding-adventures/synth-physical-granular` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial pure, zero-dependency TypeScript implementation of `SYN03` (`Float64Array` audio buffers, ES2022 `#private` encapsulation, CWE-1321 prototype-pollution immunity).
- Implemented `KarplusStrongString` (`KarplusStrongConfig`, `FractionalDelayMode`) with 1st-order Thiran allpass and 4-point centered cubic Lagrange delay tuning, 1-pole bridge lowpass damping (`|g| < 1.0`) with proved passive Lyapunov energy decay via `totalEnergySq()`, pick-position comb filtering (`0.0..=1.0`), and continuous pitch-bend / *meend* frequency glides.
- Implemented `BidirectionalWaveguide` (`BidirectionalWaveguideConfig`) coupling right-going and left-going traveling-wave delay lines between nut (`|r| <= 1.0`) and damped bridge (`|g| < 1.0`) with proved passive energy decay, pick/pickup positioning, and continuous *meend* glides.
- Implemented `ModalResonator` (`ModalMode`) supporting up to `MAX_MODES = 64` damped 2-pole conjugate resonators (`|p| < 1.0`, Nyquist guard `freqHz < 0.495 * sampleRateHz`, `decaySeconds > 0.0`), proved exact per-sample passive energy decay, and FTZ denormal flushing (`1e-30`).
- Implemented `GranularSynth` (`GranularConfig`, `GrainWindow`, `GrainInterpolation`) with bounded grain scheduler (`MAX_GRAINS = 128`, `MAX_SOURCE_SAMPLES = 16_777_216`), deterministic `SplitMix64` spray/pitch/pan jitter, equal-power overlap-normalized stereo output, and FTZ.
- Hardened against CWE-20, CWE-119, CWE-190, CWE-369, CWE-400, CWE-674, CWE-681, CWE-1321, and CWE-1333 with strict transactional `processBlock` / `renderBlock` atomicity and dedicated `tests/hostile_inputs.test.ts` + `tests/pbt.test.ts`.
