# IND03 — Indian Wind, Bowed, and Free-Reed Physical Instrument Models

**Status**: V1 specification (`indian-wind-bowed-reed` Rust crate).

## 1. Overview

`IND03` specifies four expressive Indian classical and folk acoustic instrument
models built from passive physical waveguides, nonlinear excitation valves,
formant resonator banks, and continuous *meend* / *gamaka* / *murki* pitch
ornamentation:

1. **Bansuri** — North/South Indian bamboo side-blown flute combining a
   nonlinear air-jet excitation, deterministic `SplitMix64` breath turbulence
   noise, an embouchure jet delay, and a cylindrical acoustic bore waveguide
   with half-hole / finger-hole continuous *meend* pitch glide and *gamaka* /
   *murki* ornaments.
2. **Shehnai** — Quadruple-reed conical oboe combining a pressure-controlled
   nonlinear reed valve, a conical-bore waveguide with passive bell radiation,
   a nasal/piercing formant bandpass bank (`<= MAX_FORMANTS`), and continuous
   *gayaki*-style *meend* and *gamaka* bends.
3. **Harmonium** — Indian hand-pumped free-reed aerophone combining a leaky
   coupled bellows pressure reservoir, a polyphonic key bank (up to
   `MAX_VOICES = 32` voices) with single/dual/triple reed couplers and subtle
   reed-beat detune, switchable **22-Shruti** (just-intonation Bharata ratios)
   and **12-TET** tuning, up to 4 independent drone coupler stops, and a
   passive wooden cabinet formant resonator bank.
4. **Sarangi** — Bowed fretless lute combining a Friedlander/Helmholtz
   stick-slip bow-string friction model across 3 main gut strings (*Baaj*,
   *Madhyam*, *Kharaj*) with continuous fingernail-slide *meend*, coupled
   passively via a scattering bridge junction (`|k| < 1`) to a sympathetic
   *taraf* string bank of up to `MAX_TARAF_STRINGS = 36` strings and a passive
   body formant bank.

## 2. Zero-CVE & Real-Time Audio Safety Contract

Every public entry point in `indian-wind-bowed-reed` enforces fail-closed
real-time audio and security boundaries:

| Constant | Value | Security / DSP Purpose |
|---|---|---|
| `MIN_SAMPLE_RATE_HZ` | `8_000.0` | Lower sample-rate bound (**CWE-369 / CWE-20**) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Upper sample-rate bound (**CWE-400**) |
| `MIN_FREQ_HZ` | `20.0` | Minimum playable / derived frequency in Hz |
| `MAX_FREQ_HZ` | `20_000.0` | Absolute upper frequency cap in Hz |
| `MAX_TARAF_STRINGS` | `36` | Maximum sympathetic *taraf* strings on Sarangi (**CWE-400**) |
| `MAX_VOICES` | `32` | Maximum simultaneous polyphonic voices (**CWE-400**) |
| `MAX_BLOCK_SAMPLES` | `4_096` | Maximum frames per `render_block` call (**CWE-400**) |
| `MAX_FORMANTS` | `16` | Maximum formant filters in a `FormantBank` (**CWE-400**) |
| `MAX_MAIN_STRINGS` | `3` | Main bowed gut strings on Sarangi |
| `MAX_DRONE_STOPS` | `4` | Drone coupler stops on Harmonium |
| `MAX_DELAY_SAMPLES` | `24_576` | Hard ceiling on pre-allocated waveguide delay length (**CWE-400**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold (**CWE-20**) |
| `MAX_POLE_RADIUS` | `0.9999` | Strict passive pole stability bound `|p| < 1` |
| `MAX_BRIDGE_COUPLING` | `0.98` | Strict passive bridge admittance bound `|k| < 1` |

### 2.1 Numeric Hygiene, FTZ, and Derived Frequency Clamping

1. `#![forbid(unsafe_code)]`, zero external crate dependencies (`std` only),
   zero regexes (**CWE-1333**), zero recursion (**CWE-674**), and zero heap
   allocation during `process_sample` or `render_block`.
2. **FTZ (`1.0e-30`) & Subnormal Rejection**:
   - Positive validators (`sample_rate_hz`, `frequency_hz`, `bandwidth_hz`,
     `reed_stiffness`, `bellows_capacity`, `bellows_leak_rate`, etc.) reject
     `NaN`, `±Inf`, `<= 0.0`, and positive subnormals `< SUBNORMAL_THRESHOLD`.
   - Non-negative and signed validators reject `NaN`, `±Inf`, and out-of-range
     values, and canonicalize `-0.0` and `|x| < SUBNORMAL_THRESHOLD` to `+0.0`.
   - Every config struct exposes `validate(&self) -> Result<Self, InstrumentError>`
     returning a canonicalized copy with all stored fields sanitized.
   - Internal filter/delay states flush `|x| < SUBNORMAL_THRESHOLD` and `-0.0`
     to `+0.0` on every sample.
3. **Non-Finite Output Detection Before Saturation**:
   - Any internal `NaN` or `±Inf` is detected **before** soft clipping
     (`tanh`) or denormal flushing and fails closed with
     `Err(InstrumentError::NonFiniteOutput)`.
4. **Transactional Fail-Closed Validation**:
   - Every constructor and setter validates all arguments into local variables
     before mutating `self`. A rejected call leaves instrument state unchanged.
   - `render_block` checks `output.len() <= MAX_BLOCK_SAMPLES` upfront before
     mutating `self` or `output`, and `process_sample` performs finiteness
     checks into locals so zero heap allocation occurs on the audio path.
5. **Derived Frequency Clamping**:
   - After applying *meend*, *gamaka*, *murki*, tuning ratios, or reed-beat
     detune, every instantaneous frequency is clamped to
     `[MIN_FREQ_HZ, (sample_rate_hz * 0.45).min(MAX_FREQ_HZ)]`.
6. **Passive Stability & DC Preservation**:
   - All one-pole reflection filters (`|g| < 1`, DC gain `= 1.0`), 2-pole
     formant resonators (`|p| = r < 1`, 0 DC gain), DC blockers (`|r| < 1`),
     and Sarangi scattering bridge couplings (`|k| < 1`) are strictly passive.

## 3. Shared Physical & Expression Primitives (`bore.rs`)

- **`SplitMix64`**: Deterministic 64-bit PRNG for breath turbulence and micro-jitter.
- **`WaveguideDelay`**: Pre-allocated circular delay buffer (`<= MAX_DELAY_SAMPLES`)
  with passive linear fractional-delay interpolation for artifact-free *meend*.
- **`OnePoleLoss`**: Passive DC-preserving lowpass filter `y[n] = (1 - g) * x[n] + g * y[n-1]`,
  `g in [0.0, MAX_POLE_RADIUS]`.
- **`DcBlocker`**: `y[n] = x[n] - x[n-1] + r * y[n-1]`, `r in [0.95, MAX_POLE_RADIUS]`.
- **`FormantFilter` & `FormantBank`**: Up to `MAX_FORMANTS = 16` second-order
  constant-peak bandpass resonators with pole radius
  `r = exp(-pi * bw / sr) <= MAX_POLE_RADIUS`.
- **`PitchExpression`**: Continuous cents-domain *meend* portamento glide,
  periodic *gamaka* (*kampita*) modulation, and one-shot *murki* ornamental
  turn, producing derived frequencies clamped to `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`.

## 4. Instrument Physical Models

### 4.1 Bansuri (`bansuri.rs`)

- **Excitation**: Embouchure air-jet delay line (`jet_delay = jet_ratio * bore_delay`)
  feeding a bounded nonlinear jet curve `tanh(gain * (v_jet - p_bore))` driven
  by `breath_pressure` plus `SplitMix64` breath turbulence noise.
- **Resonator**: Cylindrical bore waveguide with phase-inverting open-end
  reflection through `OnePoleLoss` and `DcBlocker`.
- **Expression**: Continuous half-hole / finger-hole *meend* pitch glide plus
  *gamaka* vibrato and *murki* inflection triggers.

### 4.2 Shehnai (`shehnai.rs`)

- **Excitation**: Pressure-controlled quadruple-reed nonlinear valve where
  pressure drop `delta_p = breath_pressure - p_bore` modulates reed aperture
  `a = clamp(reed_stiffness - 0.65 * delta_p, 0.0, 1.0)` and drives bounded
  nonlinear flow into the bore.
- **Resonator**: Conical-bore waveguide with passive reflection loss, radiation
  emphasis, and a configurable `FormantBank` (`<= 16` filters, defaulting to 4
  piercing nasal/woodwind formants around `580 Hz`, `1220 Hz`, `2450 Hz`, and
  `3650 Hz`, clamped below `0.45 * sr`).

### 4.3 Harmonium (`harmonium.rs`)

- **Bellows**: Coupled leaky pressure reservoir `dP/dt = pump_rate - leak_rate * P - load * active_flow`,
  where `pump_bellows(impulse)` and `set_pump_rate(rate)` replenish pressure and
  active keys/drones draw air.
- **Tuning**: Switchable `TuningSystem::Shruti22` (22 just-intonation Bharata
  ratios relative to `sa_freq_hz`) and `TuningSystem::TwelveTet`.
- **Reeds & Voices**: Up to `MAX_VOICES = 32` pre-allocated voices, each with
  `Single`, `Dual`, or `Triple` coupled free reeds with configurable
  `reed_detune_cents`, asymmetric free-reed brightness scaling with bellows
  pressure, plus `MAX_DRONE_STOPS = 4` independent drone stops and a passive
  wooden cabinet `FormantBank`.

### 4.4 Sarangi (`sarangi.rs`)

- **Main Strings**: 3 fretless gut strings (`Baaj`, `Madhyam`, `Kharaj`) split
  at `bow_position` into nut-side and bridge-side `WaveguideDelay` segments,
  with continuous fingernail-slide *meend* and *gamaka*/*murki* expression.
- **Bow-String Friction**: Friedlander/Helmholtz stick-slip friction curve
  `mu(v_rel) = mu_d + (mu_s - mu_d) / (1 + |v_rel| / v_scale)` driving bounded
  transverse velocity injection into the bowed string.
- **Sympathetic *Taraf* Bank & Scattering Bridge**: Up to
  `MAX_TARAF_STRINGS = 36` pre-allocated sympathetic string waveguides coupled
  passively through a normalized scattering bridge junction (`|k| < 1`) with
  positive bridge loss admittance so unbowed string-plus-bridge energy strictly
  decays over time while resonating selectively at sympathetic harmonics.
- **Body**: Passive skin-and-wood `FormantBank` (`<= MAX_FORMANTS = 16`).
