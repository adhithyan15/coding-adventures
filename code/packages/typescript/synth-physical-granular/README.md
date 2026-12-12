# @coding-adventures/synth-physical-granular

Pure, deterministic, zero-dependency physical modeling and granular cloud DSP synthesizers in TypeScript (`Float64Array`) for the synthesis engine (`SYN03`):

- **Extended Karplus-Strong Plucked String** (`KarplusStrongString`, `KarplusStrongConfig`):
  Fractional 1st-order Thiran allpass and 4-point centered cubic Lagrange delay tuning, 1-pole bridge lowpass damping (`|g| < 1.0`, proved passive Lyapunov energy decay via `totalEnergySq()`), pick-position comb filtering (`0.0..=1.0`), and continuous pitch-bend / *meend* frequency glides.
- **Bidirectional Digital Waveguide** (`BidirectionalWaveguide`, `BidirectionalWaveguideConfig`):
  Coupled right-going and left-going traveling-wave delay lines between nut (`|r| <= 1.0`) and damped bridge (`|g| < 1.0`), fractional Thiran allpass / cubic Lagrange tuning, pick-position excitation, pickup tap, *meend* glides, and proved passive Lyapunov energy decay.
- **Modal Body Resonator Bank** (`ModalResonator`, `ModalMode`):
  Up to `MAX_MODES = 64` damped 2-pole conjugate resonators (`|p| < 1.0`, Nyquist guard `freqHz < 0.495 * sampleRateHz`, `decaySeconds > 0.0`), proved exact per-sample passive energy decay, and FTZ denormal flushing (`1e-30`).
- **Granular Cloud Synthesizer** (`GranularSynth`, `GranularConfig`, `GrainWindow`, `GrainInterpolation`):
  Bounded grain scheduler (`MAX_GRAINS = 128`, `MAX_SOURCE_SAMPLES = 16_777_216`), Hann / Tukey / Gaussian windows, deterministic `SplitMix64` spray/pitch/pan jitter, linear & cubic-Hermite interpolation, overlap-normalized stereo output, and FTZ denormal flushing.

## Example

```ts
import {
  BidirectionalWaveguide,
  GrainWindow,
  GranularSynth,
  KarplusStrongString,
  ModalResonator,
  defaultBidirectionalWaveguideConfig,
  defaultGranularConfig,
  defaultKarplusStrongConfig,
  defaultModalMode,
} from "@coding-adventures/synth-physical-granular";

const sr = 48_000.0;

const string = new KarplusStrongString(sr, defaultKarplusStrongConfig());
string.pluck(0.8, 42);
const stringOut = new Float64Array(256);
string.processBlock(null, stringOut);

const waveguide = new BidirectionalWaveguide(sr, defaultBidirectionalWaveguideConfig());
waveguide.pluck(0.8, 42);
waveguide.setPitchBendSemitones(220.0, 2.0, 20.0);
const wgOut = new Float64Array(256);
waveguide.processBlock(null, wgOut);

const modal = new ModalResonator(sr, [
  { freqHz: 220.0, decaySeconds: 1.2, amplitude: 0.7 },
  { ...defaultModalMode(), freqHz: 615.0, decaySeconds: 0.5, amplitude: 0.4 },
]);
modal.strike(1.0);
const bodyOut = new Float64Array(256);
modal.processBlock(stringOut, bodyOut);

const source = new Float64Array(1024);
for (let n = 0; n < source.length; n++) source[n] = Math.sin(n * 0.05);
const granular = new GranularSynth(sr, source, {
  ...defaultGranularConfig(),
  window: GrainWindow.Hann,
});
const left = new Float64Array(256);
const right = new Float64Array(256);
granular.renderBlock(left, right);
```
