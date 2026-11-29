# SYN03 — Physical Modeling & Granular Synthesis (`synth-physical-granular`)

## 1. Purpose & Scope

`synth-physical-granular` (`SYN03`) provides deterministic, `#![forbid(unsafe_code)]`,
zero-dependency physical modeling and granular cloud DSP synthesizers in `f64`:

1. **Extended Karplus-Strong Plucked String (`KarplusStrongString`, `KarplusStrongConfig`)**:
   - Fractional delay tuning supporting both 1st-order **Thiran allpass**
     (`FractionalDelayMode::ThiranAllpass`, `H_ap(z) = (c + z^-1) / (1 + c z^-1)`
     with `delta in [0.5, 1.5]`, `|c| <= 1/3 < 1.0`) and 4-point centered
     **cubic Lagrange** interpolation (`FractionalDelayMode::LagrangeCubic`).
   - Bridge lowpass damping (`|g| < 1.0`, `MAX_BRIDGE_GAIN = 0.999_999`) with
     1-pole bridge lowpass (`0 <= a < 1.0`), proved passive Lyapunov energy
     decay via `total_energy_sq()`.
   - Pick-position comb filter (`pick_position in 0.0..=1.0`) shaping pluck
     and external excitation bursts.
   - Continuous pitch-bend / *meend* frequency glide support (`set_frequency`,
     `set_pitch_bend_semitones`, and per-sample `process_block_with_freq`).
2. **Bidirectional Digital Waveguide (`BidirectionalWaveguide`, `BidirectionalWaveguideConfig`)**:
   - Coupled right-going (`y^+`) and left-going (`y^-`) traveling-wave delay
     lines between nut (`|r_nut| <= 1.0`, default `-1.0`) and damped bridge
     (`|g_bridge| < 1.0`), with fractional Thiran allpass / cubic Lagrange
     tuning, pick-position excitation, pickup position (`0.0..=1.0`), *meend*
     glides, and proved passive Lyapunov energy decay (`total_energy_sq()`).
3. **Modal Body Resonator Bank (`ModalResonator`, `ModalMode`)**:
   - Up to `MAX_MODES = 64` damped conjugate-pole 2-pole resonators in normal
     (coupled) state-space form (`(u_i, v_i)` with `|p_i| = r_i < 1.0`),
     Nyquist guard (`0 < freq_hz < NYQUIST_GUARD_RATIO * sample_rate_hz`),
     bounded decay (`decay_seconds > 0.0`), proved exact per-sample passive
     energy decay (`E_i[n] <= r_i^2 * E_i[n-1]`) via `total_energy_sq()`, and
     FTZ denormal flushing (`SUBNORMAL_THRESHOLD = 1.0e-30`).
4. **Granular Cloud Synthesizer (`GranularSynth`, `GranularConfig`, `GrainWindow`, `GrainInterpolation`)**:
   - Bounded grain scheduler (`MAX_GRAINS = 128`,
     `MAX_SOURCE_SAMPLES = 16_777_216`).
   - Window functions: `GrainWindow::Hann`, `GrainWindow::Tukey { alpha }`,
     and `GrainWindow::Gaussian { sigma }`.
   - Deterministic `SplitMix64` jitter for source position spray, pitch spray
     (semitones), and stereo pan spray.
   - `Linear` and overflow-safe 4-point `CubicHermite` source interpolation.
   - Equal-power stereo output with overlap normalization (`window_sum.max(1.0)`)
     and FTZ denormal flushing.

## 2. Security & Zero-CVE Invariants

| Constant | Value | Purpose / CWE |
| --- | --- | --- |
| `MIN_SAMPLE_RATE_HZ` | `1.0` | Positive non-zero sample-rate lower bound (**CWE-369**) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Upper sample-rate bound (**CWE-400**) |
| `MAX_BLOCK_FRAMES` | `65_536` | Maximum frames per `process_block` / `render_block` (**CWE-400**) |
| `MAX_STRING_DELAY_SAMPLES` | `384_000` | Maximum delay-line allocation for string waveguides (**CWE-400**) |
| `MAX_BRIDGE_GAIN` | `0.999_999` | Strict `\|g\| < 1.0` bridge damping bound (**CWE-20**) |
| `NYQUIST_GUARD_RATIO` | `0.495` | Upper frequency/cutoff guard `freq_hz < 0.495 * sr` (**CWE-20**) |
| `MAX_GLIDE_MS` | `10_000.0` | Maximum portamento / *meend* glide duration (**CWE-20 / CWE-400**) |
| `MAX_MODES` | `64` | Maximum resonant modes in `ModalResonator` (**CWE-400**) |
| `MIN_DECAY_SECONDS` / `MAX_DECAY_SECONDS` | `1.0e-4` / `60.0` | Bounded positive modal T60 decay time (**CWE-20 / CWE-369**) |
| `MAX_MODE_AMPLITUDE` | `16.0` | Bounded per-mode excitation amplitude (**CWE-20**) |
| `MAX_GRAINS` | `128` | Maximum simultaneous active grains in `GranularSynth` (**CWE-400**) |
| `MAX_SOURCE_SAMPLES` | `16_777_216` | Maximum mono source buffer samples in `GranularSynth` (**CWE-400**) |
| `MIN_GRAIN_DURATION_MS` / `MAX_GRAIN_DURATION_MS` | `0.1` / `10_000.0` | Bounded positive grain duration (**CWE-20 / CWE-369**) |
| `MAX_GRAIN_DENSITY_HZ` | `2_000.0` | Bounded grain spawn density (**CWE-400**) |
| `MIN_PITCH_RATIO` / `MAX_PITCH_RATIO` | `0.0625` / `16.0` | Bounded grain playback pitch ratio (**CWE-20 / CWE-369**) |
| `MAX_PITCH_SPRAY_SEMITONES` | `24.0` | Bounded grain pitch jitter (**CWE-20**) |
| `MAX_GRAIN_GAIN` | `4.0` | Bounded grain output gain (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold flushing denormals and `-0.0` to `+0.0` (**CWE-20**) |

### CWE Hardening Summary

- **CWE-20 (Improper Input Validation)**: Every scalar configuration field,
  frequency curve element, source sample, and input sample is checked with
  `.is_finite()`. `NaN`, `±Inf`, out-of-range parameters, Nyquist violations
  (`>= 0.495 * sr`), `|bridge_gain| >= 1.0`, and invalid probabilities/ratios
  fail closed. Subnormals (`|x| < 1.0e-30`) and `-0.0` flush to `+0.0` on all
  outputs, states, and stored filter/decay coefficients (`c == 0.0 || |c| >= 1e-30`).
- **CWE-190 / CWE-681 (Integer Overflow / Safe Narrowing)**: All duration-to-sample
  and buffer-size conversions check finiteness, non-negativity, `usize::MAX`
  bounds, and structural caps before casting `f64 as usize`.
- **CWE-369 (Divide-by-Zero)**: Zero `sample_rate_hz`, zero `freq_hz`, zero
  `decay_seconds`, zero `grain_duration_ms`, zero `pitch_ratio`, zero `sigma`,
  and zero dimensions (`modes`, `source`, `max_grains`) are rejected explicitly.
- **CWE-400 (Unbounded Resource Consumption)**: Delay lines (`<= 384_000`),
  modal banks (`<= 64`), grain pools (`<= 128`), granular source buffers
  (`<= 16_777_216`), and block sizes (`<= 65_536`) are strictly capped.
- **CWE-674 (Uncontrolled Recursion)**: Zero recursion; all DSP loops are
  strictly bounded and iterative.
- **Transactional Error Atomicity**: `process_block`, `process_block_with_freq`,
  and `render_block` operate on staged state and staged output slices,
  committing to `self` and caller buffers only after every frame succeeds.

## 3. Mathematical Specifications

### 3.1 Karplus-Strong & Bidirectional Waveguide Passivity

For `FractionalDelayMode::ThiranAllpass`, total loop period `P = sr / f` is
decomposed into integer delay `D >= 1`, 1-pole bridge lowpass phase delay
`d_lp`, and Thiran allpass delay `delta in [0.5, 1.5]` with coefficient
`c = (1 - delta) / (1 + delta)` (`|c| <= 1/3`).

The Thiran allpass (`w[n] = x[n] - c w[n-1]`, `y[n] = c w[n] + w[n-1]`)
satisfies the exact time-domain identity:

```text
y[n]^2 + (1 - c^2) * w[n]^2 == x[n]^2 + (1 - c^2) * w[n-1]^2
```

The 1-pole bridge lowpass (`lp[n] = (1 - a) * u[n] + a * lp[n-1]`, `0 <= a < 1`)
followed by damping `fb[n] = g * lp[n]` (`|g| < 1`) satisfies:

```text
fb[n]^2 + (a / (1 - a)) * lp[n]^2 <= u[n]^2 + (a / (1 - a)) * lp[n-1]^2 - (1 - g^2) * lp[n]^2
```

Summing active delay-line sample squares, `(1 - c^2) * w^2`, and
`(a / (1 - a)) * lp^2` yields `total_energy_sq()`, which is provably
non-increasing on every zero-input step at fixed frequency (`V[n] <= V[n-1]`).

### 3.2 Modal Resonator Bank

Each mode `i` updates coupled state `(u_i, v_i)` with `r_i = exp(-ln(1000) / (T60_i * sr))`
clamped strictly below `1.0` (`<= 1.0 - 1.0e-9`) and flushed via FTZ:

```text
u_i[n] = r_i cos(w_i) u_i[n-1] - r_i sin(w_i) v_i[n-1] + A_i x[n]
v_i[n] = r_i sin(w_i) u_i[n-1] + r_i cos(w_i) v_i[n-1]
```

On zero input (`x[n] = 0`), `u_i[n]^2 + v_i[n]^2 = r_i^2 * (u_i[n-1]^2 + v_i[n-1]^2) < E_i[n-1]`
strictly on every single step.

### 3.3 Granular Cloud Overlap Normalization

At each stereo output frame, active grains evaluate window weight `w_k in [0, 1]`,
interpolated source sample `s_k`, and equal-power stereo gains `(g_L, g_R)`.
With `W = sum_k w_k` and normalization factor `N = max(W, 1.0)`, each grain
contributes `(w_k / N) * g_k * s_k`, preserving single-grain fades (`W <= 1.0`)
and bounding multi-grain overlap sums (`sum_k (w_k / N) <= 1.0`).

## 4. Warrant & Capability Contract

- `required_capabilities.json`: `capabilities: []` (pure computation).
- `synth-physical-granular.warrant` lives identically in `code/specs/` and
  `code/packages/rust/synth-physical-granular/`.
- Crate metadata: `#![forbid(unsafe_code)]`, zero external runtime or dev
  dependencies.
