# @coding-adventures/audio-time-pitch

Pure, deterministic, zero-dependency TypeScript audio time-stretching, phase-locked Phase Vocoder pitch-shifting, formant preservation, varispeed/beat-sync warping, and canonical 16-bit PCM WAV export (`AUD02`).

## Features

- **WSOLA Time-Stretching (`WsolaTimeStretcher`, `WsolaConfig`)**: Per-channel streaming-safe Waveform-Similarity Overlap-Add across `1..=16` interleaved channels (`timeRatio` in `[0.25, 4.0]`), periodic Hann COLA, and bounded NCC similarity search (`searchWindow <= 1024`) with flat candidate slicing and atomic rollback on error.
- **Phase-Locked Phase Vocoder & Pitch Shifter (`PhaseVocoder`, `PitchShifter`)**: Self-contained iterative radix-2 real-input FFT/IFFT (`rfftScalar` / `irfftScalar`), Laroche & Dolson `O(N)` two-pass identity phase-locking around spectral peaks, adaptive spectral-flux transient detection with phase reset, real-cepstrum envelope formant preservation (`cepstralOrder` in `[4, 128]`), and 16-tap Hann-windowed anti-aliased sinc resampling (`pitchSemitones` in `[-24.0, +24.0]`).
- **Varispeed, Tempo-Ramp & Beat-Sync Warping (`VarispeedResampler`, `varispeedResample`, `varispeedRamp`, `tempoRampWarp`, `beatSyncWarp`)**: Linked pitch+time resampling, smooth pitch-preserving tempo ramps, and piecewise monotonic `BeatAnchor` (`MAX_BEAT_ANCHORS = 4096`) warping sharing a single `WorkBudget`.
- **Unified Processor, Peak Diagnostic & WAV Export (`TimePitchProcessor`, `measurePeakFrequencyHz`)**: Uniform dispatch between `TimePitchMode.Wsola` and `TimePitchMode.PhaseVocoder`, offline rendering, canonical 16-bit PCM RIFF/WAVE export (`renderOfflineWav` returning `Uint8Array`), and STFT + parabolic spectral peak estimation.
- **Zero-CVE & Warrant Hardening**: Zero runtime dependencies, `Float64Array` audio buffers, `RingFloat64` head-pointer queues avoiding `O(N^2)` `Array.shift()`, zero `RegExp` (CWE-1333), zero recursion (CWE-674), `Map`-only dynamic lookups (CWE-1321), raw bounds checked before FTZ (`1.0e-30`) flushing, and hardened `WorkBudget` (`MAX_WORK_BUDGET = 268_435_456`) charged at every loop level.

## Usage

```ts
import {
  TimePitchMode,
  TimePitchProcessor,
  measurePeakFrequencyHz,
} from "@coding-adventures/audio-time-pitch";

const sr = 48_000.0;
const frames = 24_000;
const input = new Float64Array(frames);
for (let i = 0; i < frames; i++) {
  input[i] = 0.5 * Math.sin((2.0 * Math.PI * 440.0 * i) / sr);
}

const stretched = TimePitchProcessor.renderOffline(
  {
    mode: TimePitchMode.PhaseVocoder,
    sampleRateHz: sr,
    channels: 1,
    timeRatio: 1.0,
    pitchSemitones: 12.0,
    frameSize: 2_048,
    phaseLocking: true,
    transientReset: true,
  },
  input,
);

const peakHz = measurePeakFrequencyHz(stretched.subarray(4096, stretched.length - 4096), sr, 4_096);
```
