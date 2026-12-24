# @coding-adventures/audio-restoration

Pure, deterministic, zero-dependency audio restoration suite (`AUD03`) operating on `Float64Array` audio buffers with strict CWE-20 / CWE-190 / CWE-369 / CWE-400 / CWE-407 / CWE-674 / CWE-1321 / CWE-1333 hardening.

## Features

- **Spectral Noise Reduction (`SpectralDenoiser`)**: Iterative radix-2 `rfftScalar` / `irfftScalar` STFT noise-profile capture (`<= 512` strided frames), Ephraim-Malah decision-directed Wiener gain, triangular frequency-bin smoothing (`<= 15` bins), and safe `COLA_NORM_FLOOR = 1.0e-3` overlap-add synthesis.
- **De-Click / De-Pop / De-Crackle (`DeClicker`, `DeCrackle`)**: `O(N)` fixed-capacity `Float64Array` ring-buffer sliding slope/median/MAD detector (`<= 65` window, zero `Array.shift()`) with overshoot-clamped cubic Hermite or regularized Levinson-Durbin bidirectional AR interpolation (`<= 128` samples).
- **De-Clip (`DeClipper`)**: Contiguous same-sign peak clipping detection (`threshold in [0.1, 1.0]`, `<= 128` run length) with slope-constrained cubic Hermite or bounded Gauss-Seidel biharmonic least-squares (`"ls"`) dome restoration and headroom gain.
- **Harmonic De-Hummer (`DeHummer`)**: Self-contained Jury-verified DFII-T RBJ biquad notch cascade (`50 Hz` / `60 Hz`, `1..=10` harmonics below `0.495 * sampleRateHz`, `|p| < 1.0`) with optional bounded Goertzel adaptive frequency tracking.
- **Split-Band De-Esser (`DeEsser`)**: Self-contained Jury-verified 4th-order Linkwitz-Riley (`LR4`) crossover + RBJ bandpass sibilance detector (`[2000, 12000]` Hz) + EMA RMS squared envelope follower.
- **DC Offset & Stereo Phase Repair (`DcRemover`, `removeDcMean`, `PhaseRepair`, `repairStereoPhase`)**: Passive 1-pole DC blocker (`R in [0.95, 0.9999]`), Neumaier-compensated mean subtraction, and bounded normalized cross-correlation stereo lag/polarity alignment.
- **Unified `RestorationChain`**: Composable multi-channel (`1..=16` channels, `<= 16` stages) transactional pipeline threading a shared `WorkBudget` with atomic multi-channel writeback and rollback before state commit.

## Usage

```ts
import {
  DcRemoverConfig,
  DeClickerConfig,
  DeClipperConfig,
  DeEsserConfig,
  DeHummerConfig,
  HumFrequency,
  RestorationChain,
  SpectralDenoiser,
} from "@coding-adventures/audio-restoration";

const denoiser = new SpectralDenoiser({
  sampleRateHz: 48_000,
  fftSize: 1_024,
  hopSize: 256,
  reductionDb: 18.0,
});
denoiser.captureNoiseProfile(new Float64Array(2_048).fill(0.001));

const chain = new RestorationChain(48_000, 2);
chain.addDcRemover(new DcRemoverConfig({ poleR: 0.995 }));
chain.addDeHummer(new DeHummerConfig({ fundamental: HumFrequency.Hz60, harmonics: 5 }));
chain.addDeClicker(new DeClickerConfig());
chain.addDeClipper(new DeClipperConfig());
chain.addDeEsser(new DeEsserConfig());
chain.addSpectralDenoiser(denoiser);

const left = new Float64Array(4_096);
const right = new Float64Array(4_096);
chain.processBlock([left, right]);
```
