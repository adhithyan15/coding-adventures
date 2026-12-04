# SYN02 — 6-Operator FM / PM & Band-Limited Mip-Mapped Wavetable Synthesizer

**Status**: V1 Specification  
**Crate**: `code/packages/rust/synth-fm-wavetable` (`synth-fm-wavetable`)  
**Warrant**: `code/specs/synth-fm-wavetable.warrant`  
**Capability Profile**: Pure computation (`capabilities: []`, `#![forbid(unsafe_code)]`, zero external crate dependencies)

---

## 1. Overview

`synth-fm-wavetable` implements a deterministic, polyphonic, real-time-safe hybrid synthesizer combining two classic digital synthesis architectures inside each voice:

1. **6-Operator Phase Modulation (PM / DX-Style FM) Engine**:
   - 32 classic DX7-style routing algorithms (`1..=32`) plus a validated custom `6x6` modulation matrix with per-operator self-feedback.
   - Per-operator ratio or fixed-Hz frequency tuning, cents detune, output level, modulation index, velocity sensitivity, key-rate scaling, and 5-stage DX-style / ADSR envelope.
   - Self-feedback operator (`op[i]`) with clamped coefficient `|fb| <= 1.0` and a 2-sample averaging filter (`0.5 * (y[n-1] + y[n-2])`) placing a spectral zero at Nyquist to suppress 2-sample hunting oscillation.

2. **Band-Limited Mip-Mapped Wavetable Engine**:
   - Multi-frame wavetable banks (`1 <= N_frames <= 64`, power-of-two `frame_len` in `[64, 4096]`, default `2048`).
   - Load-time FFT-derived harmonic-truncated mip-map pyramid (radix-2 Cooley-Tukey FFT/IFFT computed strictly at load/construction time; zero FFT or heap allocation on the audio thread).
   - Smooth 2D morphing across frame position (`wt_pos` in `[0.0, 1.0]`) and phase (`Linear` or `CubicHermite` 4-point interpolation) with Nyquist-safe octave band selection and crossfading.
   - Multi-voice unison (`1..=8`) with symmetric detune (`0.0..=100.0` cents) and constant-power stereo spread (`0.0..=1.0`), plus Casio CZ-style phase distortion, bounded sinusoidal wavefolder, and 1-pole spectral tilt shaper.

3. **Polyphonic Voice Allocator & Real-Time Audio Safety**:
   - Up to `MAX_VOICES = 64` voices with deterministic `StealPolicy::{Oldest, Quietest, Lowest, Highest}`.
   - Per-channel MPE state (`[f64; 16]` for pitch bend `±96` semitones, channel aftertouch, CC74 brightness) isolated inside `VoiceAllocator` so idle/stolen slot reuse never leaks across channels and polyphonic key aftertouch is preserved across subsequent `note_on` events.
   - Per-voice LFO, zero-allocation `render_block`, strict transactional error atomicity (no caller buffer or synth state mutation on `Err`), subnormal flushing (`SUBNORMAL_THRESHOLD = 1.0e-30`), and `#![forbid(unsafe_code)]`.

---

## 2. Resource Bounds & Domain Constants

All configuration constructors and audio rendering entry points enforce hard resource and numeric bounds before allocating or mutating state:

| Constant | Value | Meaning / CWE Mitigated |
| --- | --- | --- |
| `MIN_SAMPLE_RATE_HZ` | `8_000.0` | Minimum finite sample rate (`CWE-20`, `CWE-369`) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Maximum finite sample rate (`CWE-20`) |
| `MAX_VOICES` | `64` | Maximum polyphonic voices (`CWE-400`) |
| `NUM_OPERATORS` | `6` | Fixed 6 FM operators (`OP1..OP6`, indices `0..6`) |
| `MAX_DX7_ALGORITHMS` | `32` | Valid DX7 algorithm IDs `1..=32` (`CWE-20`) |
| `MAX_MOD_INDEX` | `16.0` | Maximum modulation index / matrix entry in radians (`CWE-20`, `CWE-681`) |
| `MAX_FEEDBACK` | `1.0` | Maximum self-feedback coefficient magnitude (`|fb| <= 1.0`) |
| `MAX_OP_RATIO` | `64.0` | Maximum operator frequency ratio (`[0.0, 64.0]`) |
| `MAX_OP_FIXED_HZ` | `190_000.0` | Maximum fixed operator frequency (`[0.0, 190_000.0]`) |
| `MAX_DETUNE_CENTS` | `1_200.0` | Operator detune bounds (`[-1200.0, 1200.0]`) |
| `MAX_FRAMES` | `64` | Maximum frames per wavetable bank (`CWE-400`) |
| `MIN_FRAME_LEN` | `64` | Minimum power-of-two wavetable frame length |
| `DEFAULT_FRAME_LEN` | `2048` | Default power-of-two wavetable frame length |
| `MAX_FRAME_LEN` | `4096` | Maximum power-of-two wavetable frame length (`CWE-400`) |
| `MAX_WAVETABLE_SAMPLE` | `16.0` | Maximum wavetable sample magnitude (`|s| <= 16.0`, `CWE-681`) |
| `MAX_BLOCK_SAMPLES` | `4096` | Maximum frames per `render_block` call (`1..=4096`, `CWE-400`) |
| `MAX_UNISON` | `8` | Maximum wavetable unison stack (`1..=8`, `CWE-400`) |
| `MAX_UNISON_DETUNE_CENTS` | `100.0` | Maximum unison detune spread (`[0.0, 100.0]`) |
| `MAX_WAVEFOLD_DRIVE` | `16.0` | Maximum wavefolder drive (`[1.0, 16.0]`) |
| `MAX_PITCH_BEND_SEMITONES` | `96.0` | Maximum pitch bend (`[-96.0, 96.0]`) |
| `MAX_ENV_SECONDS` | `120.0` | Maximum finite envelope stage duration (`[0.0, 120.0]`) |
| `MAX_LFO_HZ` | `200.0` | Maximum LFO frequency (`[0.0, 200.0]`, runtime `< 0.495 * sr`) |
| `MAX_MASTER_GAIN` | `2.0` | Maximum master output gain (`[0.0, 2.0]`) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold for state & filter/envelope coefficients (`CWE-681`) |

---

## 3. 6-Operator FM / Phase Modulation (PM) Engine

### 3.1 Phase Modulation Equation

Each operator `i in 0..6` maintains a phase accumulator `phi[i] in [0, TAU)` and two previous outputs `(y_prev1[i], y_prev2[i])`.

At sample rate `sr` and note pitch `f_note`:

```text
f_op[i] = match freq_mode[i] {
    Ratio(r)   => f_note * r * 2^(detune_cents[i] / 1200.0),
    FixedHz(f) => f        * 2^(detune_cents[i] / 1200.0),
}
```

If `f_op[i] <= 0.0` or `f_op[i] >= 0.495 * sr`, the phase increment is `0.0` and the operator emits `0.0` (strict Nyquist guard; no aliasing). Otherwise:

```text
phase_inc[i] = TAU * f_op[i] / sr
phi[i]       = (phi[i] + phase_inc[i]).rem_euclid(TAU)
```

Operators are evaluated in reverse index order `i = 5, 4, 3, 2, 1, 0` (`OP6` down to `OP1`):

```text
fb_avg[i]   = 0.5 * (y_prev1[i] + y_prev2[i])
mod_sum[i]  = fb[i] * fb_avg[i]
            + sum_{j > i} M[i][j] * y_curr[j]
            + sum_{j < i} M[i][j] * y_prev1[j]
y_curr[i]   = flush_denormal(amp[i] * sin(phi[i] + mod_sum[i]))
```

Notice:
- Because all 32 DX7 algorithms are strict DAGs (`j > i`), every modulator `j` in a DX7 routing is evaluated in the current sample with zero extra latency.
- Arbitrary back-edges `j < i` in a `Custom` `6x6` matrix deterministically use `y_prev1[j]` (1-sample delay), preventing algebraic loops.
- Self-feedback `fb[i]` (`|fb[i]| <= 1.0`) multiplies the 2-sample average `0.5 * (y_prev1[i] + y_prev2[i])`, which places a zero at Nyquist (`H(z) = (1 + z^-1)/2`, `H(-1) = 0`) and eliminates high-feedback Nyquist hunting oscillation.
- Because `|amp[i]| <= 1.0`, `|M[i][j]| <= 16.0`, and `|fb[i]| <= 1.0`, `mod_sum[i]` is always finite and bounded (`|mod_sum[i]| <= 97.0`), and `sin(phi[i] + mod_sum[i])` is always finite in `[-1.0, 1.0]`.

### 3.2 Classic 32 DX7-Style Algorithms

Operators are numbered `1..=6` (`OP1` = index `0` .. `OP6` = index `5`). Every algorithm specifies carrier operators (summed and normalized by `1 / sqrt(num_carriers)` or `1 / num_carriers` to stay bounded in `[-1.0, 1.0]`), modulator edges `src -> dst`, and the designated self-feedback operator `fb_op`:

| Alg | Carriers | Modulation Edges (`src -> dst`) | Feedback Op |
| --- | --- | --- | --- |
| 1 | `1, 3` | `6->5, 5->4, 4->3, 2->1` | `OP6` |
| 2 | `1, 3` | `6->5, 5->4, 4->3, 2->1` | `OP2` |
| 3 | `1, 4` | `6->5, 5->4, 3->2, 2->1` | `OP6` |
| 4 | `1, 4` | `6->5, 5->4, 3->2, 2->1` | `OP4` |
| 5 | `1, 3, 5` | `6->5, 4->3, 2->1` | `OP6` |
| 6 | `1, 3, 5` | `6->5, 4->3, 2->1` | `OP5` |
| 7 | `1, 3` | `6->5, 5->3, 4->3, 2->1` | `OP6` |
| 8 | `1, 3` | `6->5, 5->3, 4->3, 2->1` | `OP4` |
| 9 | `1, 3` | `6->5, 5->3, 4->3, 2->1` | `OP2` |
| 10 | `1, 4` | `6->4, 5->4, 3->2, 2->1` | `OP3` |
| 11 | `1, 4` | `6->4, 5->4, 3->2, 2->1` | `OP6` |
| 12 | `1, 3` | `6->3, 5->3, 4->3, 2->1` | `OP2` |
| 13 | `1, 3` | `6->3, 5->3, 4->3, 2->1` | `OP6` |
| 14 | `1, 3` | `6->4, 5->4, 4->3, 2->1` | `OP6` |
| 15 | `1, 3` | `6->4, 5->4, 4->3, 2->1` | `OP2` |
| 16 | `1` | `6->5, 5->3, 4->3, 3->1, 2->1` | `OP6` |
| 17 | `1` | `6->5, 5->3, 4->3, 3->1, 2->1` | `OP2` |
| 18 | `1` | `6->5, 5->4, 4->3, 3->1, 2->1` | `OP3` |
| 19 | `1, 4, 5` | `6->5, 6->4, 3->2, 2->1` | `OP6` |
| 20 | `1, 2, 4` | `6->4, 5->4, 3->2, 3->1` | `OP3` |
| 21 | `1, 2, 4, 5` | `6->5, 6->4, 3->2, 3->1` | `OP3` |
| 22 | `1, 3, 4, 5` | `6->5, 6->4, 6->3, 2->1` | `OP6` |
| 23 | `1, 2, 4, 5` | `6->5, 6->4, 3->2` | `OP6` |
| 24 | `1, 2, 3, 4, 5` | `6->5, 6->4, 6->3` | `OP6` |
| 25 | `1, 2, 3, 4, 5` | `6->5, 6->4` | `OP6` |
| 26 | `1, 2, 4` | `6->4, 5->4, 3->2` | `OP6` |
| 27 | `1, 2, 4` | `6->4, 5->4, 3->2` | `OP3` |
| 28 | `1, 3, 6` | `5->4, 4->3, 2->1` | `OP5` |
| 29 | `1, 2, 3, 5` | `6->5, 4->3` | `OP6` |
| 30 | `1, 2, 3, 6` | `5->4, 4->3` | `OP5` |
| 31 | `1, 2, 3, 4, 5` | `6->5` | `OP6` |
| 32 | `1, 2, 3, 4, 5, 6` | *(all carriers, additive)* | `OP6` |

### 3.3 Operator Velocity, Key-Rate Scaling, and 5-Stage / ADSR Envelope

- **Velocity Sensitivity**: `vel_scale = (1.0 - vel_sens) + vel_sens * velocity` (`velocity in [0.0, 1.0]`, `vel_sens in [0.0, 1.0]`).
- **Key-Rate Scaling**: `rate_mul = 2.0^(key_rate_scaling * (note - 60.0) / 24.0)` (`key_rate_scaling in [0.0, 1.0]`), bounded and clamped so ultra-short stage durations (`stage_seconds * sr / rate_mul <= 1.0`) snap cleanly to instantaneous transition (`step = 1.0`) without `1 / (t * sr) -> +Inf -> 0.0` lockup.
- **5-Stage Envelope** (`OperatorEnvelopeStage::{Idle, Delay, Attack, Decay1, Decay2, Sustain, Release}`):
  - `Delay` (`delay_seconds`, level `0.0`) -> `Attack` (`attack_seconds`, linear ramp `0.0 -> 1.0`) -> `Decay1` (`decay1_seconds`, ramp `1.0 -> break_level`) -> `Decay2` (`decay2_seconds`, ramp `break_level -> sustain_level`) -> `Sustain` (`sustain_level`) -> `Release` (`release_seconds`, ramp `current -> 0.0` on `note_off`).
  - `OperatorEnvelopeConfig::adsr(attack, decay, sustain, release)` sets `delay_seconds = 0.0`, `decay1_seconds = decay`, `break_level = sustain`, `decay2_seconds = 0.0`.

---

## 4. Band-Limited Mip-Mapped Wavetable Engine

### 4.1 Load-Time FFT Mip-Map Pyramid

At bank construction (`WavetableBank::from_frames` or built-in preset constructors):
1. Validate `1 <= num_frames <= 64`, `frame_len` is a power of two in `[64, 4096]`, all frames have length `frame_len`, and all samples are finite (`!NaN`, `!Inf`) with `|s| <= MAX_WAVETABLE_SAMPLE (16.0)`, flushing subnormals `< 1.0e-30` to `0.0`. Verify inverse FFT outputs are finite.
2. For each frame, compute the iterative radix-2 complex FFT of length `L = frame_len`.
3. Generate `num_levels = log2(L)` octave mip levels `m = 0..num_levels` with maximum harmonic `k_max(m) = (L / 2) >> m` down to `k_max = 1`:
   - Zero every bin `k` with `k_max < k < L - k_max`.
   - For `k_max >= 4`, apply a smooth cosine taper on the top 12.5% of retained bins (`(7 * k_max / 8)..=k_max`) to suppress Gibbs ringing while preserving strictly zero energy above `k_max`.
   - Run the inverse radix-2 FFT, take real parts, flush subnormals `< 1.0e-30` to `0.0`, and store `mip_levels[m][frame_idx][0..L]`.

### 4.2 Audio-Thread Playback (Zero Allocations, Zero Runtime FFT)

1. **Nyquist Mip Selection**:
   - For instantaneous frequency `f0` and sample rate `sr`: if `f0 <= 0.0` or `f0 >= 0.495 * sr`, emit `0.0`.
   - Otherwise `max_safe_k = floor(0.49 * sr / f0).max(1.0)`.
   - Select the finest mip level `m` with `k_max(m) <= max_safe_k` (and optionally blend with coarser level `m + 1`, whose `k_max(m + 1) < k_max(m) <= max_safe_k`, so both levels are strictly band-limited below Nyquist).
2. **2D Interpolation**:
   - **Frame axis**: `wt_pos in [0.0, 1.0]` interpolates linearly between adjacent frames `f0_idx` and `f1_idx`.
   - **Sample axis**: Supports `SampleInterpolation::Linear` and `SampleInterpolation::CubicHermite` (4-point Catmull-Rom using bitmask `& (L - 1)` indexing).
3. **Phase Distortion, Wavefolder, Spectral Tilt, and Unison**:
   - **Phase Distortion** (`pd_amount in [0.0, 1.0]`): piecewise-linear phase warp around `pivot = 0.5 - 0.45 * pd_amount` (`pd_amount == 0.0` is exact identity).
   - **Wavefolder** (`wavefold_drive in [1.0, 16.0]`, `wavefold_mix in [0.0, 1.0]`): closed-form O(1) sinusoidal folder `(x * wavefold_drive * FRAC_PI_2).sin()` blended with `x` via `wavefold_mix`.
   - **Spectral Tilt** (`spectral_tilt in [-1.0, 1.0]`): per-channel 1-pole crossover (`lp + a * (x - lp)`, `hp = x - lp`, `out = flush_denormal(x + tilt * (hp - lp) * 0.5)`, `tilt == 0.0` is exact bypass).
   - **Unison** (`1..=8` voices, detune `0.0..=100.0` cents, stereo spread `0.0..=1.0`): symmetric detune offsets, deterministic phase spread, constant-power pan, normalized by `1.0 / unison_voices`.

---

## 5. Zero-CVE Hardening & Assurance Summary

- **CWE-20 (Improper Input Validation)**: All config structs, sample rates (`[8000.0, 384000.0]`), algorithm IDs (`1..=32`), custom `6x6` matrix entries, wavetable dimensions, MIDI channels (`0..16`), MIDI notes (`0..128`), velocities (`[0.0, 1.0]`), and block lengths (`1..=4096`) are validated before state mutation.
- **CWE-190 / CWE-369 / CWE-681 (Overflow, Div-by-Zero, Float Hazards)**: Zero-length/oversized blocks rejected; `attack_samples <= 1.0` snapped to `1.0` (never `1/0 -> +Inf -> 0.0`); all arithmetic bounded; output checked finite and flushed at `SUBNORMAL_THRESHOLD = 1.0e-30`.
- **CWE-400 / CWE-674 / CWE-835 (DoS / Recursion / Infinite Loops)**: Strict caps (`MAX_VOICES = 64`, `MAX_FRAMES = 64`, `MAX_FRAME_LEN = 4096`, `MAX_BLOCK_SAMPLES = 4096`, `MAX_UNISON = 8`); strictly iterative radix-2 FFT and DSP loops; zero audio-thread heap allocations.
- **Transactional Atomicity**: `FmWavetableSynth::render_block` validates inputs and stages voice/LFO/filter updates so an `Err` never leaves partial mutations in caller buffers or synthesizer state.
