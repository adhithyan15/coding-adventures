# IND02 — Indian Plucked & Drone Instruments (Physical / Waveguide Synthesis)

**Status**: V1 specification (`indian-plucked-drone` Rust crate).

**Scope**: Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency, real-time-safe physical and waveguide synthesis models for Indian classical plucked and drone instruments:

1. **Passive *Jawari* Curved-Bridge Nonlinearity & *Jiva* Thread** (`jawari.rs`) — Asymmetric grazing bridge reflection (`|R_jawari| <= 1.0`) with envelope-modulated allpass contact dispersion producing evolving harmonic shimmer and formant sweeps, plus *jiva* cotton-thread grazing micro-impulses bounded strictly within the passive reflection envelope.
2. **Sympathetic *Taraf* String Bank** (`taraf.rs`) — Up to `MAX_TARAF_STRINGS = 16` high-Q waveguide strings coupled passively to the main bridge via bridge admittance `|k| < 1.0`, resonating selectively when matching fundamental or harmonic frequencies are played.
3. **Tanpura** (`tanpura.rs`) — 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*, *Ni-Sa-Sa-Sa*) and 5-string drone cycles with a sample-accurate continuous pluck scheduler, curved *jawari* bridge modulation, *jiva* cotton-thread buzzing micro-impulses, passive *tumbi* gourd resonance, and strict passive energy bounds.
4. **Sitar** (`sitar.rs`) — Main *baj* melody string supporting continuous *meend* string-pulling pitch bends up to `+700` cents without fret-step artifacts, rhythmic *chikari* drone strings, 11–13 tuned *taraf* sympathetic strings (configurable up to `MAX_TARAF_STRINGS = 16`), *jawari* bridge, and gourd/soundboard modal body.
5. **Sarod, Rudra / Saraswati Veena, and Santoor** (`instruments.rs`) —
   - **Sarod**: Fretless metal-fingerboard waveguide with smooth *meend* glides (`[-700, +700]` cents), crisp *java* plectrum transient, *chikari* + *taraf* bank, and warm lower-brightness *chamra*/wood body resonance.
   - **Rudra / Saraswati Veena**: Plucked waveguide with *gamaka* / *kampita* deflection modulation, optional *tala* drone strings, and rich hollow *tumbi* gourd modal body resonator (`<= MAX_MODES = 32` passive damped modes).
   - **Santoor**: Hammered box-zither multi-course strings (`<= MAX_STRINGS = 32` total strings across courses) with dual-strike *mezrab* mallet excitation, short bright decay, course detune shimmer, and trapezoid box modal resonance.

## 1. Relationship to Existing Specs

`IND02` sits alongside `DAW01` (`daw-envelope-lfo`) and `MUS05` (`musical-instruments`) without depending on `dsp-filters` (`AF-04a`) or `audio-mixer-realtime`. All synthesis, delay interpolation, one-pole damping, allpass dispersion, and modal body resonators are self-contained inside `indian-plucked-drone` using only `std`.

## 2. Hardening, Real-Time Audio Safety & Zero-CVE Guarantees

Every public constructor, setter, and audio-rendering entry point enforces fail-closed security and real-time audio invariants:

| Constant | Value | Purpose |
|---|---|---|
| `MIN_SAMPLE_RATE_HZ` | `8_000.0` | Lower sample-rate bound preventing aliasing/division errors (**CWE-369**) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Upper sample-rate bound bounding delay line allocation (**CWE-400**) |
| `MIN_STRING_FREQ_HZ` | `20.0` | Lower string fundamental bound capping max delay length (**CWE-400**) |
| `MAX_STRING_FREQ_HZ` | `12_000.0` | Upper string fundamental bound (also clamped to `0.45 * sample_rate_hz`) (**CWE-20**) |
| `MAX_TARAF_STRINGS` | `16` | Maximum sympathetic *taraf* strings per bank (**CWE-400**) |
| `MAX_STRINGS` | `32` | Maximum strings in any single instrument (**CWE-400**) |
| `MAX_BLOCK_SAMPLES` | `4_096` | Maximum samples in a single `render_block` call (**CWE-400**) |
| `MAX_MODES` | `32` | Maximum modal resonances in a `ModalBodyResonator` (**CWE-400**) |
| `MAX_DELAY_SAMPLES` | `20_000` | Hard upper bound on any waveguide circular delay buffer (**CWE-400**) |
| `MAX_MEEND_CENTS` | `700.0` | Maximum upward *meend* string-pull pitch bend in cents (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold flushing IEEE 754 denormals and `-0.0` to `+0.0` (**CWE-20**) |

### Security & Passivity Invariants

- **CWE-20 (Improper Input Validation & Numeric Hygiene)**: All floating-point parameters (`sample_rate_hz`, frequencies, gains, bridge curvature, grazing threshold, *jiva* depth, bridge admittance `k`, *meend* cents, *gamaka* rate/depth, modal parameters) are validated with `.is_finite()`. `NaN`, `+Inf`, `-Inf`, and out-of-range values fail closed with `IndianInstrumentError`. Every state update and output sample flushes subnormals (`|x| < SUBNORMAL_THRESHOLD`) and `-0.0` to canonical `+0.0`.
- **CWE-369 / CWE-190 (Division by Zero / Integer Overflow)**: Zero sample rates, zero frequencies, zero cycle periods, and zero grazing thresholds are rejected before division. Buffer indices use bounded modular arithmetic and `checked_mul`/`checked_add`.
- **CWE-400 (Bounded Resources & Zero Real-Time Allocation)**: All delay lines, modal states, and string banks are pre-allocated during construction, strictly bounded by `MAX_STRINGS = 32`, `MAX_TARAF_STRINGS = 16`, `MAX_MODES = 32`, and `MAX_DELAY_SAMPLES = 20_000`. `process_sample` and `render_block` perform **zero heap allocations**.
- **CWE-1333 (Zero Regexes)**: No regular expressions or `regex` dependencies anywhere in the crate.
- **Transactional `render_block`**: All `render_block` (and `render_block_with_meend`) calls validate `output.len() <= MAX_BLOCK_SAMPLES` and any control-slice lengths and elements *before* mutating any internal DSP state or writing to `output`. Any error leaves the instrument state completely unchanged.
- **Passive *Jawari* & *Taraf* Stability**:
  - For every input `x`, the *jawari* bridge reflection gain satisfies `|R_jawari(x)| <= 1.0`, the internal grazing allpass filter has unit magnitude `|H_ap(e^{jw})| = 1.0` (`|a| <= 0.85`), and the bridge damping one-pole lowpass has gain `<= 1.0`.
  - Sympathetic *taraf* bridge coupling enforces `|k| < 1.0` (further scaled by `1 / max(1, count)` on return coupling so total closed-loop energy is strictly non-expansive).
  - Unexcited waveguides decay monotonically to `0.0` (flushed by FTZ) with zero self-oscillation or feedback blowup.

## 3. Physical Models

### 3.1 Fractional-Delay Plucked Waveguide (`waveguide.rs`)

Each string is modeled as a digital waveguide loop of length `L = sample_rate_hz / f_eff`, where `f_eff = freq_hz * 2^(bend_cents / 1200)`. Fractional delay `L = N + frac` (`0 <= frac < 1`) uses continuous linear interpolation between adjacent samples `(1 - frac) * buf[idx0] + frac * buf[idx1]`, ensuring:
1. Smooth, click-free continuous pitch bends (*meend* / *gamaka*) across integer sample boundaries without fret-step quantization artifacts.
2. Strict convex combination passivity (`|interp| <= max(|s0|, |s1|)`).

Pluck excitation injects a deterministic `SplitMix64` burst shaped by a pluck-position comb filter (`x[n] - x[n - p]`, `p = round(pluck_pos * L)`) and plectrum brightness lowpass into the pre-allocated delay line.

### 3.2 Passive *Jawari* Curved Bridge (`jawari.rs`)

```text
string incoming wave x ─► [Asymmetric Grazing Gain r(x)] ─► [Unit-Norm Dispersive Allpass a(env)] ─► [Bridge Damping LP] ─► reflected wave y
                                      │                                                                                          │
                                      └──────────► [Jiva Thread Micro-Impulse Modulator (bounded)] ──────────────────────► bridge force tap
```

1. **Asymmetric Grazing Reflection**: Pressing into the curved bridge (`x < 0`) incurs higher grazing contact attenuation than lifting away (`x >= 0`), generating rich even and odd upper harmonics while keeping `0 < r(x) <= 1.0`.
2. **Formant Sweep Dispersion**: A passive first-order allpass filter (`|a(env)| <= 0.85`) varies its pole smoothly with the bridge envelope follower `env`, shifting partial phases and producing the characteristic evolving *jawari* formant bloom.
3. ***Jiva* Thread Buzz**: For Tanpura (and optional subtle sitar/veena settings), a high-passed grazing micro-impulse near zero-crossings within the active grazing window modulates the bridge output tap without ever increasing loop reflection magnitude above `1.0`.

### 3.3 Sympathetic *Taraf* Bank (`taraf.rs`)

`TarafBank` owns `0..=MAX_TARAF_STRINGS` (`16`) high-Q waveguide strings coupled via bridge admittance `k` (`|k| < 1.0`). Each sample:
1. Bridge velocity `v_b` feeds `k * v_b` into each *taraf* waveguide.
2. When `v_b` contains energy at or near a *taraf* string's tuned fundamental `f_i` (or harmonic `m * f_i`), round-trip phase alignment accumulates sympathetic energy passively (`loop_gain < 1.0`).
3. Off-resonance frequencies destructively interfere in the *taraf* delay loops, leaving non-matching *taraf* strings at negligible energy.

### 3.4 Instrument Architectures

- **Tanpura (`TanpuraSynth`)**: 4-string (`PaSaSaSa`, `MaSaSaSa`, `NiSaSaSa`) or 5-string (`FiveStringPaSaSaSa`) or custom tuning up to `MAX_STRINGS`. Cyclic pluck scheduler triggers strings sequentially at `pluck_interval_seconds`, feeding *jawari* bridges with *jiva* thread shimmer and a passive *tumbi* gourd resonator.
- **Sitar (`SitarSynth`)**: 1 main *baj* string with continuous *meend* (`0.0..=700.0` cents) + *jawari* bridge, 2–3 *chikari* drone strings, 11–13 (up to `16`) *taraf* strings coupled via bridge admittance `|k| < 1`, and gourd/soundboard modal body.
- **Sarod (`SarodSynth`)**: Fretless *baj* waveguide with smooth portamento/*meend* (`-700.0..=700.0` cents), sharp *java* plectrum transient, *chikari* strings, *taraf* bank, and warm lower-brightness *chamra* membrane + wood modal body.
- **Rudra / Saraswati Veena (`VeenaSynth`)**: Plucked melody string with built-in *gamaka* / *kampita* deflection modulation (`rate_hz`, `depth_cents`), 3 *tala* drone strings, mild *jawari*, and deep hollow *tumbi* gourd modal body (`<= MAX_MODES = 32`).
- **Santoor (`SantoorSynth`)**: Multi-course hammered zither (`<= MAX_STRINGS = 32` strings, e.g., 10 triple-string courses = 30 strings) with subtle course detune shimmer, dual-strike *mezrab* mallet excitation, short bright decay, and wooden box modal body.

## 4. Public API Summary

- Errors & Bounds: `IndianInstrumentError`, `MIN_SAMPLE_RATE_HZ`, `MAX_SAMPLE_RATE_HZ`, `MIN_STRING_FREQ_HZ`, `MAX_STRING_FREQ_HZ`, `MAX_TARAF_STRINGS`, `MAX_STRINGS`, `MAX_BLOCK_SAMPLES`, `MAX_MODES`, `MAX_DELAY_SAMPLES`, `MAX_MEEND_CENTS`, `SUBNORMAL_THRESHOLD`.
- Core DSP: `PluckedString`, `StringParams`, `JawariBridge`, `JawariConfig`, `TarafBank`, `TarafConfig`, `ModalBodyResonator`, `ModalSpec`.
- Instruments: `TanpuraSynth`, `TanpuraConfig`, `TanpuraTuning`, `SitarSynth`, `SitarConfig`, `SarodSynth`, `SarodConfig`, `VeenaSynth`, `VeenaConfig`, `VeenaVariant`, `SantoorSynth`, `SantoorConfig`, `SantoorCourse`.
- Verification Contract: `code/specs/indian-plucked-drone.warrant` (byte-identical to `code/packages/rust/indian-plucked-drone/indian-plucked-drone.warrant`).
