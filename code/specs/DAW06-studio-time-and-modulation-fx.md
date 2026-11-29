# DAW06 — Studio Time & Modulation FX (`daw-time-fx`)

## 1. Purpose & Scope

`daw-time-fx` (`DAW06`) provides five deterministic, `#![forbid(unsafe_code)]`,
zero-dependency studio time-based and modulation DSP processors in `f64` for
digital audio workstations:

1. **Modulated Stereo & Ping-Pong Tape Delay (`TapeDelay`, `DelayMode`)**:
   - `DelayMode::Stereo` (independent per-channel delay loops) and
     `DelayMode::PingPong` (circular cross-channel feedback, L <-> R in stereo).
   - 4-point cubic Hermite fractional delay interpolation up to
     `MAX_DELAY_SECONDS = 10.0`.
   - Feedback bounded to `|g| <= MAX_FEEDBACK (0.995)` with proved passive
     energy decay.
   - Optional LFO wow/flutter delay modulation, 1-pole tape damping lowpass,
     soft `tanh` tape saturation (`|sat(x)| <= |x|`), and FTZ denormal flushing.
2. **Multi-Voice Chorus (`Chorus`)**:
   - Stereo/multichannel multi-voice (`1..=MAX_VOICES`, `MAX_VOICES = 8`)
     modulated fractional cubic-Hermite delay lines.
   - Configurable voice count, LFO rate, modulation depth, base delay, phase
     spread across voices and channels, optional bounded feedback
     (`|g| <= 0.995`), and wet/dry mix with FTZ.
3. **Through-Zero Flanger (`ThroughZeroFlanger`)**:
   - Dual delay lines per channel (fixed reference line `D_ref` + LFO-modulated
     line `D_mod(t)`) whose relative delay smoothly crosses through `0.0`
     (`D_mod < D_ref`, `D_mod == D_ref`, `D_mod > D_ref`).
   - Configurable polarity inversion (`invert: bool`) for deep comb
     cancellation at the zero-crossing instant, feedback `|g| <= 0.995`, stereo
     phase spread, wet/dry mix, and FTZ.
4. **All-Pass Phaser (`Phaser`)**:
   - Cascaded 1st-order bilinear all-pass stages (`1..=MAX_STAGES`,
     `MAX_STAGES = 16`).
   - Exponential LFO frequency sweep strictly bounded inside
     `0 < min_freq_hz <= max_freq_hz < NYQUIST_GUARD_RATIO * sample_rate_hz`
     (`0.495 * sr`).
   - Feedback `|g| <= 0.995` (proved BIBO stable since `|H_ap(e^{jw})| == 1`),
     stereo phase spread, wet/dry mix, and FTZ.
5. **Algorithmic Reverb (`FdnReverb`, `FdnMatrix`)**:
   - 8-channel unitary Feedback Delay Network supporting both normalized
     `Hadamard` (`H_8`) and `Householder` (`I - 0.25 * 1 * 1^T`) orthogonal
     scattering matrices.
   - Eight mutually prime (distinct prime) delay lengths dynamically scaled by
     `sample_rate_hz` and `room_size`, bounded RT60 decay (`0.05..=30.0 s`) and
     high-frequency damping (`0 < damping_hz < 0.495 * sr`), optional pre-delay
     (`0.0..=250.0 ms`), proved Lyapunov energy decay, wet/dry mix, and FTZ.

## 2. Security & Zero-CVE Invariants

| Constant | Value | Purpose / CWE |
| --- | --- | --- |
| `MIN_SAMPLE_RATE_HZ` | `1.0` | Positive non-zero sample-rate lower bound (**CWE-369**) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Upper sample-rate bound (**CWE-400**) |
| `MAX_CHANNELS` | `16` | Maximum channels per processor (**CWE-400**) |
| `MAX_BLOCK_FRAMES` | `65_536` | Maximum frames per `process_block` call (**CWE-400**) |
| `MAX_DELAY_SECONDS` | `10.0` | Maximum tape delay buffer duration (**CWE-400**) |
| `MAX_FEEDBACK` | `0.995` | Maximum feedback magnitude `|g| <= 0.995` (**CWE-20**) |
| `MAX_VOICES` | `8` | Maximum voices in `Chorus` (**CWE-400**) |
| `MAX_STAGES` | `16` | Maximum all-pass stages in `Phaser` (**CWE-400**) |
| `FDN_CHANNELS` | `8` | Fixed 8-channel FDN tank size (**CWE-400**) |
| `NYQUIST_GUARD_RATIO` | `0.495` | Upper filter/damping cutoff `freq_hz < 0.495 * sr` (**CWE-20**) |
| `MAX_LFO_RATE_HZ` | `20.0` | Upper LFO modulation rate bound (**CWE-20**) |
| `MAX_MOD_DEPTH_MS` | `50.0` | Upper delay modulation depth bound (**CWE-400**) |
| `MAX_CHORUS_BASE_DELAY_MS` | `50.0` | Upper chorus base delay bound (**CWE-400**) |
| `MAX_FLANGER_DELAY_MS` | `50.0` | Upper flanger center delay bound (**CWE-400**) |
| `MIN_RT60_SECONDS` / `MAX_RT60_SECONDS` | `0.05` / `30.0` | Bounded FDN reverberation time (**CWE-20 / CWE-369**) |
| `MIN_ROOM_SIZE` / `MAX_ROOM_SIZE` | `0.1` / `2.0` | Bounded FDN room-size scale (**CWE-20 / CWE-400**) |
| `MAX_PRE_DELAY_MS` | `250.0` | Bounded FDN pre-delay (**CWE-400**) |
| `MAX_DRIVE` | `10.0` | Bounded tape saturation drive (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold flushing denormals and `-0.0` to `+0.0` (**CWE-20**) |

### CWE Hardening Summary

- **CWE-20 (Improper Input Validation)**: All configuration scalars and every
  input sample in `process_block` are validated with `.is_finite()`. `NaN`,
  `±Inf`, out-of-range parameters, invalid Nyquist bounds, and invalid `mix`
  (`not in 0.0..=1.0`) or `|feedback| > 0.995` fail closed. Subnormals
  (`|x| < 1.0e-30`) and `-0.0` flush to `+0.0`.
- **CWE-190 / CWE-369 (Integer Overflow / Division by Zero)**: Delay buffer
  lengths and frame capacities use checked `f64 -> usize` conversion bounds and
  `checked_add` / `checked_mul`. Zero sample rate, zero channel count, zero
  voice/stage count, and zero RT60 fail with explicit `ZeroDivision` /
  `ZeroDimension` errors.
- **CWE-400 (Resource Exhaustion)**: All delay lines, channel counts, voice
  counts, all-pass stage counts, and block sizes are statically capped upfront
  before allocation.
- **CWE-674 (Unbounded Recursion)**: Strictly iterative; zero recursion.
- **CWE-681 (Numeric Conversion Safety)**: Checked range validation precedes
  all integer casts; extreme finite samples (`±f64::MAX`, `1.0e155`, `1.0e250`)
  use overflow-safe scaling in cubic Hermite interpolation, convex mixing,
  voice averaging, and 8x8 unitary transforms so finite inputs do not spuriously
  overflow to `NaN` or `+Inf`.
- **Strict Transactional Error Atomicity**: Every `process_block` call validates
  slice shapes and all samples upfront and stages all state updates and output
  samples before committing to `self` and caller slices. Any error (including a
  mid-block `NonFiniteOutput`) leaves both caller buffers and processor state
  byte-for-byte unchanged.

## 3. Mathematical Specification

### 3.1 Cubic Hermite Fractional Delay Interpolation
For integer delay `int_d >= 2` and fractional offset `t in [0, 1)` between
samples `y0 = x[n - int_d]` and `y1 = x[n - int_d - 1]` with neighbours
`ym1 = x[n - int_d + 1]` and `y2 = x[n - int_d - 2]`:

```text
w_m1(t) = -0.5 * t * (1 - t)^2
w_0(t)  =  1.0 - 2.5 * t^2 + 1.5 * t^3
w_1(t)  =  0.5 * t + 2.0 * t^2 - 1.5 * t^3
w_2(t)  = -0.5 * t^2 * (1 - t)
y(t)    = w_m1 * ym1 + w_0 * y0 + w_1 * y1 + w_2 * y2
```

For `1.0 <= d < 2.0`, linear interpolation between `d = 1` and `d = 2` avoids
aliasing the unwritten write slot; for `0.0 <= d < 1.0`, feedforward taps
interpolate linearly between `input` (`d = 0`) and `d = 1` while feedback loops
read at `d >= 1.0` to prevent algebraic loops. When `max(|ym1|, |y0|, |y1|, |y2|) > 1.0e290`,
inputs are scaled by `0.25` prior to weighting and clamped to `[-f64::MAX, f64::MAX]`
upon rescaling.

### 3.2 Tape Delay Feedback Loop & Energy Decay
For `|feedback| <= 0.995`, 1-pole lowpass damping `lp[n] = (1 - a) * x[n] + a * lp[n-1]`
(`a = exp(-2 * pi * damping_hz / sr) in (0, 1)`), and soft saturation
`sat(u) = tanh(drive * u) / drive` (or `u` when `drive == 0.0`):
- `|H_lp(e^{jw})| <= 1.0` for all `w`.
- `|sat(u)| <= |u|` for all real `u` (since `|tanh(z)| <= |z|`).
- Therefore the closed-loop return gain satisfies `|fb(u)| <= |feedback| <= 0.995 < 1.0`,
  proving strict L2/Linf ringdown energy decay to zero under zero input.

### 3.3 Through-Zero Flanger
Per channel, a reference line holds `D_ref` samples (`center_delay_ms`) and a
modulated line tracks `D_mod(t) = D_ref + depth_samples * sin(phi(t))` with
`depth_ms <= center_delay_ms` (`D_mod(t) >= 0`). Wet output is
`0.5 * (ref_delayed + polarity * mod_delayed)` (`polarity = -1` when `invert`,
else `+1`), crossing exact zero relative delay whenever `sin(phi(t)) == 0`.

### 3.4 All-Pass Phaser
Each stage `k in 0..stages` is a bilinear 1st-order all-pass filter:

```text
t = tan(pi * f_c(t) / fs),   a = (t - 1) / (t + 1),   |a| < 1
y_k[n] = a * x_k[n] + s_k[n-1]
s_k[n] = x_k[n] - a * y_k[n]
```

where `f_c(t) = min_freq_hz * (max_freq_hz / min_freq_hz)^u(t)` with
`u(t) = 0.5 * (1 + sin(phi(t))) in [0, 1]`. Every stage satisfies
`|H_k(e^{jw})| == 1.0` identically, so outer feedback `|g| <= 0.995` is
provably BIBO stable by the small-gain theorem.

### 3.5 8-Channel Unitary FDN Reverb & Lyapunov Decay Proof
Reference primes `[1103, 1327, 1559, 1801, 2089, 2411, 2777, 3187]` at `48 kHz`
are scaled by `(sr / 48_000.0) * room_size` and snapped upward to 8 distinct
prime integers (`>= 2`), ensuring pairwise coprimality (`gcd(d_i, d_j) == 1`).

Per-line RT60 decay gains are:

```text
g_i = ftz(10^(-3.0 * d_i / (sample_rate_hz * rt60_seconds)))   in {0.0} U [1e-30, 1.0)
```

Each line applies `w_i = g_i * x_i[n]` followed by 1-pole lowpass damping
`y_i[n] = (1 - alpha) * w_i + alpha * y_i[n-1]` (`alpha in (0, 1)`), and feeds
unitary mixing `U * y[n]` (`||U y||_2 == ||y||_2` for both `H_8` Hadamard and
`I - 0.25 * 1 * 1^T` Householder) back into the delay lines.

Defining the tank + filter Lyapunov energy:

```text
V[n] = sum_{i=0..7} ( sum_{k=1..d_i} buf_i[k]^2 + (alpha / (1 - alpha)) * y_i[n]^2 )
```

with zero input, Jensen's inequality gives `(1 + c) y_i[n]^2 - c y_i[n-1]^2 <= g_i^2 x_i[n]^2`
(`c = alpha / (1 - alpha)`), and unitarity of `U` yields:

```text
V[n] - V[n-1] <= sum_{i=0..7} (g_i^2 - 1) * x_i[n]^2 <= 0
```

proving strict passive energy decay on every sample.
