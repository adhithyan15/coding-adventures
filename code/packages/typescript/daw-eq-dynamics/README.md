# @coding-adventures/daw-eq-dynamics

Pure, deterministic, zero-dependency studio equalization, dynamic range processing, brickwall true-peak limiting, noise gating, and ITU-R BS.1770-4 loudness metering (`DAW05`) for TypeScript (`Float64Array`).

## Features

- **8-Band Parametric EQ (`ParametricEq`)**: `MAX_EQ_BANDS = 8`, ZDF State-Variable (`ZdfSvf`) and DFII-T biquad (`BiquadDf2t`) topologies across `Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, and `HighShelf`, with explicit Jury stability-triangle and pole-radius verification (`|p| < 1`), Nyquist guard (`0 < freqHz < 0.495 * sampleRateHz`), and FTZ denormal flushing (`1e-30`).
- **VCA / RMS Compressor (`Compressor`)**: `DetectionMode.Peak` and `DetectionMode.Rms` (overflow-safe scaled EMA RMS), C1-continuous soft knee (`0.0..=48.0 dB`), ratio (`1.0..=100.0`), lookahead (`0.0..=50.0 ms`), optional external sidechain, and linked/unlinked detection.
- **Brickwall Lookahead Limiter (`LookaheadLimiter`)**: Bounded lookahead (`0.0..=50.0 ms`), 4x polyphase true-peak detector with O(1) monotonic sliding-window minimum, and closed-form per-frame ceiling enforcement (`post.truePeak <= ceilingLinear + 1e-9`).
- **Noise Gate / Expander (`NoiseGate`)**: Open threshold, downward expansion ratio, hysteresis (`0.0..=24.0 dB`), attack/hold/release state machine (`Closed`, `Open`, `Hold`), floor (`-120.0..=0.0 dB`), and optional external sidechain.
- **ITU-R BS.1770-4 Loudness & 4x True-Peak Meter (`LoudnessMeter`)**: Exact 48 kHz Table 1/2 K-weighting and bilinear-warped general sample rates (`8_000..=384_000 Hz`), 400 ms momentary LUFS, 3.0 s short-term LUFS, O(1)-memory 14,000-bin two-stage gated integrated LUFS (`-70.0 LUFS` absolute / `-10.0 LU` relative), cumulative RMS, and 4x polyphase true-peak.

## Usage

```ts
import {
  ParametricEq,
  EqBandType,
  EqTopology,
  LookaheadLimiter,
  defaultLookaheadLimiterConfig,
  LoudnessMeter,
} from "@coding-adventures/daw-eq-dynamics";

const eq = new ParametricEq(48_000, 2, [
  {
    enabled: true,
    bandType: EqBandType.Peaking,
    topology: EqTopology.ZdfSvf,
    freqHz: 1_000,
    q: 1.0,
    gainDb: 3.0,
  },
]);

const left = new Float64Array(512);
const right = new Float64Array(512);
eq.processBlock([left, right]);

const limiter = new LookaheadLimiter(48_000, 2, defaultLookaheadLimiterConfig());
limiter.processBlock([left, right]);

const meter = new LoudnessMeter(48_000, 2);
const snap = meter.processBlock([left, right]);
console.log(snap.integratedLufs, snap.truePeakDbfs);
```

## Security & Hardening

- Zero runtime dependencies (`dependencies: {}`) and empty `required_capabilities.json` (`[]`).
- Strict `Float64Array` validation with aliasing checks for mutable channel and external sidechain buffers.
- Pre-FTZ raw numeric bounds checks, `Number.isFinite` / `Number.isSafeInteger` validation, CWE-400 resource caps, zero recursion (CWE-674), zero regular expressions (CWE-1333), and transactional fail-closed atomicity on error.
