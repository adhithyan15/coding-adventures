# SYN01 — Subtractive Polyphonic Synthesizer (`synth-subtractive`)

## 1. Purpose & Scope

`synth-subtractive` (`SYN01`) provides a pure, deterministic, `#![forbid(unsafe_code)]`,
zero-dependency polyphonic subtractive synthesizer engine in IEEE-754 `f64`
without depending on `dsp-filters` (`AF-04a`) or any unmerged crates:

1. **PolyBLEP Oscillators & Unison (`PolyBlepOscillator`, `OscWaveform`)**:
   - Waveforms: `Saw`, `Square`, `Triangle`, `Sine`, `SubOsc`, and `Noise`.
   - Band-limited PolyBLEP anti-aliasing on `Saw`, `Square`, and `SubOsc`
     discontinuities; stateless PolyBLAMP corner-smoothing on `Triangle`.
   - Pulse-Width Modulation (PWM) duty cycle bounded to `0.05..=0.95`
     (`MIN_DUTY_CYCLE..=MAX_DUTY_CYCLE`).
   - Deterministic `SplitMix64` PRNG for `Noise` synthesis and stereo jitter.
   - Unison stack (`1..=MAX_UNISON`, `MAX_UNISON = 8`) with symmetric detune
     (`0.0..=MAX_DETUNE_CENTS`, `1200.0` cents) and equal-power stereo spread
     (`0.0..=1.0`).
2. **Resonant ZDF SVF & 24 dB/oct Ladder Filter (`ZdfSvfFilter`, `LadderFilter`, `FilterMode`)**:
   - Modes: `Lowpass`, `Highpass`, `Bandpass`, `Notch`.
   - Bounded cutoff frequency (`20.0..=0.45 * sample_rate_hz`, requiring
     `0.45 * sr >= 20.0`), bounded resonance (`0.0..=0.995` for SVF,
     `0.0..=0.99` for 4-pole ladder so `k = 4 * resonance <= 3.96 < 4.0`),
     and bounded input saturation drive (`0.1..=10.0`).
   - Overflow-safe `tanh` nonlinear saturation (`safe_tanh`) guaranteeing bounded,
     finite output on **all** finite inputs (`[-f64::MAX, f64::MAX]`).
   - Proved Lyapunov passive zero-input decay on `ZdfSvfFilter`
     (`E[n] = ic1eq^2 + ic2eq^2`, `E[n] <= E[n-1]` even under dynamic cutoff
     modulation) and sector-bounded asymptotic stability on `LadderFilter`.
   - Flush-to-Zero (FTZ) denormal flushing (`SUBNORMAL_THRESHOLD = 1.0e-30`) on
     all state variables, outputs, and stored filter coefficients
     (`g == 0.0 || g >= SUBNORMAL_THRESHOLD`).
3. **Deterministic Polyphonic Voice Allocator & Per-Voice Modulation (`VoiceAllocator`, `StealPolicy`, `SubtractiveSynth`)**:
   - Up to `MAX_VOICES = 64` polyphonic voices with deterministic voice
     stealing (`StealPolicy::{Oldest, Quietest, Lowest, Highest}`).
   - Per-voice dual ADSR envelopes (`AdsrEnvelope`: amp + filter) with
     exponential decay/release, zero-duration guards, and FTZ coefficients.
   - Per-voice `Lfo` (`LfoWaveform::{Sine, Triangle, Saw, Square, SampleAndHold}`)
     modulating pitch, filter cutoff, and PWM duty cycle.
   - Expressive MIDI / MPE controls: note velocity (`0.0..=1.0`), per-channel
     and polyphonic aftertouch (`0.0..=1.0`), MPE CC#74 timbre/slide
     (`0.0..=1.0`), and MPE per-channel pitch bend (`-96.0..=96.0` semitones).
   - Transactional stereo `render_block(&mut self, left, right)`: validates
     buffer lengths and frames before staging; never mutates caller buffers or
     synth state on error.

## 2. Security & Zero-CVE Invariants

| Constant | Value | Purpose / CWE |
| --- | --- | --- |
| `MIN_SAMPLE_RATE_HZ` | `1.0` | Positive non-zero sample-rate lower bound (**CWE-369**) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Upper sample-rate bound (**CWE-400**) |
| `MAX_BLOCK_FRAMES` | `65_536` | Maximum frames per `process_block` / `render_block` (**CWE-400**) |
| `MAX_UNISON` | `8` | Maximum unison oscillator voices (**CWE-400**) |
| `MAX_VOICES` | `64` | Maximum polyphonic synth voices (**CWE-400**) |
| `MIN_OSC_FREQ_HZ` | `0.01` | Minimum oscillator frequency preventing subnormal `dt` (**CWE-20 / CWE-369**) |
| `OSC_NYQUIST_RATIO` | `0.495` | Upper oscillator frequency guard `freq <= 0.495 * sr` (**CWE-20**) |
| `MIN_DUTY_CYCLE` / `MAX_DUTY_CYCLE` | `0.05` / `0.95` | Bounded square-wave PWM duty cycle (**CWE-20**) |
| `MAX_DETUNE_CENTS` | `1200.0` | Maximum unison detune spread in cents (**CWE-20**) |
| `MIN_CUTOFF_HZ` | `20.0` | Lower filter cutoff frequency in Hz (**CWE-20 / CWE-369**) |
| `FILTER_NYQUIST_RATIO` | `0.45` | Upper filter cutoff ratio `cutoff <= 0.45 * sr` (**CWE-20**) |
| `MAX_SVF_RESONANCE` | `0.995` | Bounded SVF resonance ensuring `k >= 0.01` (**CWE-20**) |
| `MAX_LADDER_RESONANCE` | `0.99` | Bounded 4-pole ladder resonance ensuring `k = 4r <= 3.96 < 4` (**CWE-20**) |
| `MIN_FILTER_DRIVE` / `MAX_FILTER_DRIVE` | `0.1` / `10.0` | Bounded nonlinear saturation drive (**CWE-20 / CWE-369**) |
| `MAX_ADSR_SECONDS` | `60.0` | Maximum per-stage ADSR duration in seconds (**CWE-400**) |
| `MAX_LFO_RATE_HZ` | `100.0` | Maximum LFO rate in Hertz (**CWE-20**) |
| `MAX_PITCH_BEND_SEMITONES` | `96.0` | MPE pitch-bend range `±96` semitones (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold flushing denormals and `-0.0` to `+0.0` (**CWE-20**) |

### CWE Hardening Summary

- **CWE-20 (Improper Input Validation)**: All floating-point parameters and
  input audio samples are validated with `.is_finite()`. `NaN`, `+Inf`, `-Inf`,
  invalid MIDI channels (`> 15`), invalid MIDI notes (`> 127`), out-of-range
  duty cycles, cutoffs, resonances, drives, pitch bends, and buffer shape
  mismatches fail closed with typed `SynthError`.
- **CWE-190 / CWE-681 (Integer Overflow / Safe Float-to-Int & Extreme Finite Math)**:
  All counts and capacities use checked integer arithmetic (`checked_mul`,
  `checked_add`). Extreme finite sample inputs (`±f64::MAX`) are handled safely
  via `safe_tanh` and overflow-safe scaling so intermediate sums never produce
  spurious `NaN` or `±Inf`.
- **CWE-369 (Division by Zero)**: Sample rates `<= 0.0`, zero oscillator/filter
  frequencies, zero drive, zero frames division, and zero unison/voice counts
  are explicitly guarded before any division.
- **CWE-400 (Resource Exhaustion)**: Upfront bounds (`MAX_VOICES = 64`,
  `MAX_UNISON = 8`, `MAX_BLOCK_FRAMES = 65_536`, `MAX_SAMPLE_RATE_HZ = 384_000.0`)
  bound memory allocation and worst-case CPU work per block.
- **CWE-674 (Unbounded Recursion)**: Strictly iterative loops across all DSP
  processing, voice stealing, and block rendering; zero recursion anywhere in
  the crate.
- **Strict Transactional Atomicity**: `ZdfSvfFilter::process_block`,
  `LadderFilter::process_block`, `PolyBlepOscillator::process_block`,
  `PolyBlepOscillator::render_stereo_block`, and `SubtractiveSynth::render_block`
  stage mutations on cloned state and output buffers, committing only after all
  frames succeed without error.

## 3. Mathematical Guarantees

### 3.1 ZDF SVF Passive Lyapunov Energy Decay

In the Trapezoidal State Variable Filter (`ZdfSvfFilter`), with normalized
integrator gain `g = tan(pi * fc / sr) > 0` and damping `k = 2 * (1 - r) >= 0.01`,
the capacitor/inductor states `(ic1eq, ic2eq)` satisfy:

```text
E[n] = ic1eq[n]^2 + ic2eq[n]^2
E[n] - E[n-1] = 4 * g * v1 * x_in - 4 * g * k * v1^2
```

When `x_in = 0`, `E[n] - E[n-1] = -4 * g * k * v1^2 <= 0` identically for **any**
cutoff `g > 0`, even when `fc` varies per sample. When `|x_in| <= 1.0`,
`E[n]` is strictly bounded above (`|v1| > 1/k` forces `E[n] < E[n-1]`).

### 3.2 4-Pole ZDF Ladder Stability

Each stage uses `G = g / (1 + g) in (0, 1)` and feedback `k = 4 * r <= 3.96 < 4.0`.
Input passes through `x_in = safe_tanh(drive * x) in [-1, 1]` and the closed-loop
excitation `u0 = (x_in - k * S) / (1 + k * G^4)` passes through the odd
sector-bounded nonlinearity `2.0 * safe_tanh(0.5 * u0) in [-2, 2]`, guaranteeing
all 4 stage states remain strictly bounded and asymptotically stable for every
finite input in `[-f64::MAX, f64::MAX]`.

### 3.3 Coefficient & State FTZ Hygiene

Every stored coefficient (filter `g`, `G`, `a1..a3`, envelope `decay_coeff`,
`release_coeff`, oscillator `dt`) passes through `flush_coeff` (`|c| < 1e-30 -> 0.0`),
and every state variable and output sample passes through `flush_denormal`
(`|x| < 1e-30 -> +0.0`), guaranteeing zero IEEE-754 hardware subnormals.

## 4. Warrant & Capability Contract

- `required_capabilities.json`: `capabilities: []` (pure DSP computation).
- `synth-subtractive.warrant` is stored byte-for-byte identically at:
  - `code/specs/synth-subtractive.warrant`
  - `code/packages/rust/synth-subtractive/synth-subtractive.warrant`
- Crate metadata: `#![forbid(unsafe_code)]`, zero external runtime or dev
  dependencies.
