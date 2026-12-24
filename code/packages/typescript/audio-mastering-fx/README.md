# @coding-adventures/audio-mastering-fx

Pure, deterministic, zero-dependency studio mastering DSP suite (`AUD05`) operating on in-memory `Float64Array` and `number[]` buffers with strict CWE-20 / CWE-190 / CWE-367 / CWE-369 / CWE-400 / CWE-407 / CWE-674 / CWE-1321 / CWE-1333 hardening.

## Features

- **4-Band LR4 Multiband Compressor & 4x True-Peak Limiter (`MultibandCompressor`, `LookaheadLimiter`, `measureTruePeak`)**: Phase-aligned tree-topology 4th-order Linkwitz-Riley crossovers (`|p| < 1.0`, Jury-verified), per-band soft-knee compressor, and 4x ITU-R BS.1770-4 polyphase true-peak brickwall lookahead limiter with an `O(1)` ring-buffer monotonic window.
- **31-Band ISO Graphic EQ & Match EQ (`GraphicEq`, `MatchEq`, `SpectralProfile`)**: Standard 31-band 1/3-octave ISO centers (`20 Hz..20 kHz`) skipping bands above `0.45 * sr`, Jury-verified DFII-T peaking biquads in `[-18, +18] dB`, and symmetric Hann-windowed Parseval spectral profile matching.
- **Parametric & Linear-Phase EQ (`ParametricEq`, `EqBand`, `LinearPhaseEq`)**: Up to 8-band ZDF State-Variable (TPT SVF) and DFII-T Biquad parametric equalizer plus zero-phase FFT overlap-save FIR equalizer.
- **Mid-Side Stereo Imager & Sidechain Auto-Duck (`MidSideImager`, `encodeMidSide`, `decodeMidSide`, `AutoDuck`)**: Bit-clean identity at `width = 1.0`, optional LR4 mono-bass crossover with matched mid all-pass compensation, and hold/attack/release sidechain ducking.
- **Partitioned FFT Convolution Reverb (`ConvolutionReverb`)**: Uniformly partitioned overlap-save frequency-domain convolution (`MAX_IR_SAMPLES = 960_000`, `MAX_PARTITIONS = 512`, `blockSize in [64, 4096]`) using self-contained iterative radix-2 `rfftScalar` / `irfftScalar`.
- **16/24-bit Dithering (`DitherProcessor`)**: Deterministic `BigInt` SplitMix64 TPDF and error-feedback noise-shaped dithering (`NONE`, `TPDF`, `NOISE_SHAPED`).
- **Warrant Contract & Hardened `WorkBudget`**: Exact-domain Warrant v1 boundary validators (`audio-mastering-fx.warrant`) and shared `WorkBudget` with upfront bounds checks, single-snapshot getter TOCTOU protection, and atomic in-place writeback with rollback.

## Usage

```ts
import {
  AutoDuck,
  ConvolutionReverb,
  DitherMode,
  DitherProcessor,
  GraphicEq,
  LookaheadLimiter,
  MidSideImager,
  MultibandCompressor,
} from "@coding-adventures/audio-mastering-fx";

const sr = 48_000;
const left = new Float64Array(1_024).fill(0.25);
const right = new Float64Array(1_024).fill(-0.25);

const eq = new GraphicEq(sr, 2);
eq.setBandGainDb(17, 3.0);
eq.processBlock([left, right]);

const mb = new MultibandCompressor(sr, 2, { ceilingDb: -1.0 });
mb.processBlock([left, right]);

const dither = new DitherProcessor(2, { bitDepth: 16, mode: DitherMode.TPDF });
dither.processBlock([left, right]);
```

## Verification

```sh
npm ci --offline
npx tsc --noEmit
npx tsc -p tsconfig.test.json --noEmit
npm run build
npm test
```
