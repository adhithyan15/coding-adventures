# IND04 — Indian Percussion Physical Synthesis & Deterministic Bol/Tala Engine

**Status**: V1.1 specification (`indian-percussion` across Rust, Python, TypeScript, ISO C17, ISO C++17).

## 1. Overview

`IND04` specifies physical modal-membrane and coupled Helmholtz air-cavity
synthesizers for six classical and folk Indian percussion instruments, paired
with a deterministic zero-regex *Bol* notation parser and a tempo-locked *Tala*
audio renderer:

1. **Tabla** — North Indian dual-drum pair:
   - **Dayan** (right-hand wooden treble drum with circular *syahi* iron-paste
     central loading): harmonic modal partials (`1:2:3:4:5` harmonic-series
     membrane modes plus chaati/rim partials) with stroke-specific radial
     excitation weights and modal damping for `Na`/`Ta`, `Tin`, `Tun`, `Te`/`Ti`,
     and `Re`.
   - **Bayan** (left-hand brass/copper kettle bass drum with off-center *syahi*):
     low membrane modal cluster coupled passively to a Helmholtz kettle air-cavity
     resonator (`|k| < 1`), with continuous heel-pressure pitch-bend (*meend*)
     modulation for `Ge`/`Ghe`, damped slap `Ke`/`Ka`, and sharp rim-accent
     `Kat`.
   - **Compound Strokes**: `Dha` (`Na` + `Ge`), `Dhin` (`Tin` + `Ge`), and
     crisp articulated `Tit` / `Tirakit`.
2. **Mridangam** — South Indian double-headed jackfruit-wood barrel drum:
   - Treble head (*valanthalai*) loaded with *soru*/*karanai* paste producing
     strong harmonic partials (`1:2:3:4:5`) and characteristic *chapu* overtone
     ring (`Nam`, `Chapu`, `Ta`, `Ki`, `Dhin`).
   - Bass head (*thoppi*) temporarily loaded with wheat/semolina paste producing
     deep sub-fundamental pitch-drop resonance and expressive *gumki* pitch
     modulation (`Tha`, `Thom`, `Gumki`), coupled through the barrel cavity.
3. **Pakhawaj** — North Indian double-headed barrel drum:
   - Heavy *syahi*-loaded treble *dayan* membrane with rich low-mid harmonic
     sustain (`Ta`, `Na`, `Ti`, `Ra`, `Ki`, `Dhin`, `Dha`) coupled via the
     barrel air chamber to an *atta* (wheat-dough) loaded bass *bayan* with deep
     pitch-drop modes (`Thom`, `Ge`, `Kat`).
4. **Ghatam** — South Indian baked-clay pot percussion instrument:
   - Coupled Helmholtz mouth-to-cavity air resonance (modulated continuously by
     abdomen-aperture occlusion for *gumki* pitch bends) interacting with bright,
     high-Q ceramic shell modal partials (`1.0, 2.76, 4.18, 5.92, 7.64`) for
     `Tha`, `Ki`, `Ta`, `Nam`, and `Gumki` strokes.
5. **Kanjira** — South Indian jackfruit-wood frame drum:
   - Lizard-skin (*udumbu*) membrane with continuous finger-pressure pitch-bend
     modulation coupled to a high-frequency metallic *jingle*/*ghungroo* burst
     resonator driven by a deterministic `SplitMix64` micro-impact envelope for
     `Ta`, `Tha`, `Ki`, `Nam`, and `Gumki` strokes.
6. **Dholak** — North/folk double-headed wooden barrel drum:
   - Crisp *chaati* treble membrane (`Na`, `Ta`, `Tin`) paired with a pitch-bent
     *dugga* bass head (`Ge`, `Ke`) and compound strokes (`Dha`, `Dhin`) through
     a coupled wooden shell resonator.
7. **Deterministic Zero-Regex *Bol* Parser & *Tala* Renderer**:
   - Bounded iterative *Bol* parser (`MAX_BOL_BYTES = 16_384`,
     `MAX_BOL_TOKENS = 2_048`, `MAX_SUBDIV = 16`, `MAX_GROUP_DEPTH = 4`, zero
     regexes **CWE-1333**, zero recursion **CWE-674**) supporting whitespace,
     `|` vibhag/bar boundaries, `-` rests, `,` delimiters, and `[...]` rhythmic
     subdivision groupings across Tabla, Pakhawaj, and Mridangam *bols* (e.g.,
     `Dha Dhin Dhin Dha | Dha Tin Tin Ta`, `Ta Ki Ta`, `Ti Ra Ki Ta`,
     `Dha [Ti Ra Ki Ta] Dhin Na`).
   - Tempo-locked `TalaRenderer` (`tempo_bpm in [20.0, 400.0]`,
     `MAX_BLOCK_SAMPLES = 4_096`) producing clean, phase-coherent, finite audio
     with zero heap allocation on `process_sample` or `render_block`.

## 2. Zero-CVE & Real-Time Audio Safety Contract

Every public entry point in `indian-percussion` enforces fail-closed real-time
audio and security boundaries:

| Constant | Value | Security / DSP Purpose |
|---|---|---|
| `MIN_SAMPLE_RATE_HZ` | `8_000.0` | Lower sample-rate bound (**CWE-369 / CWE-20**) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Upper sample-rate bound (**CWE-400**) |
| `MIN_FREQ_HZ` | `20.0` | Minimum playable / derived modal frequency in Hz |
| `MAX_FREQ_HZ` | `20_000.0` | Absolute upper modal frequency cap in Hz |
| `MAX_MODES` | `32` | Maximum coupled modal resonators per bank (**CWE-400**) |
| `MAX_BLOCK_SAMPLES` | `4_096` | Maximum frames per `render_block` call (**CWE-400**) |
| `MAX_BOL_BYTES` | `16_384` | Maximum input byte length for *Bol* strings (**CWE-400**) |
| `MAX_BOL_TOKENS` | `2_048` | Maximum parsed *Bol* events (**CWE-400**) |
| `MAX_SUBDIV` | `16` | Maximum subdivision density per beat group (**CWE-400 / CWE-369**) |
| `MAX_GROUP_DEPTH` | `4` | Maximum iterative `[...]` nesting depth (**CWE-674 / CWE-400**) |
| `MIN_TEMPO_BPM` | `20.0` | Minimum *Tala* tempo in BPM (**CWE-369**) |
| `MAX_TEMPO_BPM` | `400.0` | Maximum *Tala* tempo in BPM (**CWE-400**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold (**CWE-20**) |
| `MAX_POLE_RADIUS` | `0.9999` | Strict passive modal pole bound `|p| < 1` |
| `MAX_COUPLING` | `0.98` | Strict passive Helmholtz / head coupling bound `|k| < 1` |
| `MAX_BEND_CENTS` | `2_400.0` | Maximum continuous heel / *gumki* pitch excursion (+/- 2 octaves) |

### 2.1 Numeric Hygiene, Atomicity, and Stability Invariants

1. **Zero Unsafe, Zero External Dependencies, Zero Regexes**:
   `#![forbid(unsafe_code)]`, `std`-only crate (`required_capabilities.json`
   `capabilities = []`), zero regexes (**CWE-1333**), zero recursion
   (**CWE-674**), and zero heap allocation on `process_sample` / `render_block`.
2. **Subnormal Rejection & FTZ Canonicalization (`1.0e-30`)**:
   - Positive validators (`sample_rate_hz`, `fundamental_hz`, `decay_seconds`,
     `tempo_bpm`, etc.) reject `NaN`, `±Inf`, `<= 0.0`, and positive subnormals
     `< SUBNORMAL_THRESHOLD`.
   - Every config struct implements `validate(&self) -> Result<Self, PercussionError>`
     returning a canonicalized copy with `-0.0` and `|x| < SUBNORMAL_THRESHOLD`
     flushed to `+0.0` on all stored fields.
   - Internal resonator states and outputs flush `|x| < SUBNORMAL_THRESHOLD` and
     `-0.0` to `+0.0` on every sample.
3. **Transactional Fail-Closed Atomicity**:
   - All constructors, setters, and parsers validate every input and compute
     derived state into local variables before mutating `self`. A rejected call
     never leaves partial mutations.
4. **Derived Frequency Clamping**:
   - Every derived instantaneous modal frequency (including harmonic partials,
     heel-pressure *meend*, *gumki* sweeps, and ceramic/jingle partials) is
     clamped to `[MIN_FREQ_HZ, (sample_rate_hz * 0.45).min(MAX_FREQ_HZ)]`.
5. **Strict Unit-Circle Modal Stability (`|p| < 1`)**:
   - Modal resonators use a passive 2D coupled-form state-space rotation
     `[u'; v'] = r * R(omega) * [u; v] + [drive; 0]` where `0 < r <= MAX_POLE_RADIUS < 1`.
     Because `R(omega)` is orthogonal (`||R(omega)||_2 = 1`), eigenvalues remain
     strictly inside the unit circle (`|p| = r < 1`) even under rapid pitch-bend
     modulation.
   - Helmholtz cavity and inter-head coupling coefficients satisfy
     `|k| <= MAX_COUPLING < 1.0`.
   - Non-finite intermediate states are caught prior to `safe_soft_clip` (`tanh`)
     and fail closed with `Err(PercussionError::NonFiniteOutput)`.

## 3. Acoustic Models

### 3.1 Loaded Modal Membrane (`ModalResonator` & `ModalBank`)
Each mode `i` with derived frequency `f_i` (clamped to `[MIN_FREQ_HZ, sr * 0.45]`)
and decay time `tau_i` computes pole radius `r_i = exp(-1.0 / (tau_i * sr))`
clamped to `[0.0, MAX_POLE_RADIUS]`, angular step `omega_i = 2 * pi * f_i / sr`,
and advances via:

```text
u_next = r_i * (cos(omega_i) * u - sin(omega_i) * v) + gain_i * drive
v_next = r_i * (sin(omega_i) * u + cos(omega_i) * v)
```

For *syahi* / *soru*-loaded treble membranes (*Dayan*, *Mridangam Valanthalai*,
*Pakhawaj Dayan*), mode ratios align closely to harmonic integers
`[1.0, 2.0, 3.0, 4.0, 5.0]` plus rim partials (`1.59, 2.92, 4.15`), weighted
by radial strike position (`Na`/`Ta` balances fundamental `0.48` with singing
2nd harmonic `1.05*h + 0.15` and restrained upper partials `0.50*h, 0.18*h, 0.07*h`
plus short skin slap `0.20, 0.10`; `Tin` balances `1,2,3`; `Tun` emphasizes `n=1`;
`Te`/`Ti` uses heavy center damping). On *Dayan* `Na`/`Ta`/`Tin`, a subtle
natural membrane-tension pitch-drop (`+35 -> 0` cents over `18 ms`) models the
initial finger-impact displacement while preserving stroke decay scaling and
passive pole bounds (`|p| < 1`).

Tuned *Tabla* modal tables and balance (`TablaConfig`):
- **Dayan (`DAYAN_MODE_SPECS`)**: `1.00 (gain=1.00, decay=0.38s)`,
  `2.00 (0.72, 0.28s)`, `3.00 (0.32, 0.13s)`, `4.00 (0.11, 0.055s)`,
  `5.00 (0.04, 0.028s)`, `1.59 (0.13, 0.032s)`, `2.92 (0.06, 0.020s)`, scaled by
  `0.72` at output (`dayan_level = 0.72`).
- **Bayan (`BAYAN_MODE_SPECS`)**: `BayanConfig` defaults `fundamental_hz = 82.41`
  (E2), `cavity_hz = 96.0`, `cavity_coupling = 0.55`, `heel_pressure = 0.25`,
  `damping = 0.18`; mode table `1.00 (1.60, 0.52s)`, `1.58 (0.28, 0.18s)`,
  `2.00 (0.18, 0.12s)`, `2.68 (0.06, 0.045s)`, `3.45 (0.03, 0.022s)`, scaled by
  `0.92` at output (`bayan_level = 1.25`).

### 3.2 Coupled Helmholtz Cavity (`HelmholtzCavity`)
For kettle and pot drums (*Bayan*, *Ghatam*, *Mridangam/Pakhawaj* barrels), a
Helmholtz cavity mode at `f_h` couples bidirectionally with the primary membrane
mode via bounded passive admittance `k` (`|k| <= MAX_COUPLING`):

```text
membrane_drive = excitation + k * cavity_pressure
cavity_drive   = membrane_displacement * k_rad
```

Heel pressure or abdomen occlusion `p in [0.0, 1.0]` smoothly scales the active
resonant pitch (upward *meend* / *gumki* glide) via `cents_to_ratio` without
double-counting: on *Bayan*, `heel_cents = heel_pressure * 260.0` is applied once
as the pitch baseline while `Ge`/`Ghe` glide smoothly from `heel_cents - 110` up
to `heel_cents + 170` cents over `140 ms` (supporting live `set_heel_pressure`
updates without retriggering).

### 3.3 Strike Transient, Passive Noise Low-Pass & Metallic Jingle Burst
Strike impacts combine a velocity-scaled half-sine mallet/palm/finger-pad impulse
(`pulse_ms = 2.4 / 3.0 / 3.2` on *Dayan* `Na`/`Tin`/`Tun`; `8.0 / 8.8` on *Bayan*
`Ge`/`Ghe`) with a short exponentially decaying deterministic `SplitMix64` noise
burst shaped by a passive 1-pole low-pass filter inside `StrikeExcitation`:

```text
y[n] = y[n-1] + alpha * (x[n] - y[n-1]),   0 < alpha = 1 - exp(-2*pi*f_c / sr) <= 1
```

State `noise_lp_state` is FTZ-flushed via `flush_denormal` on every sample and
cleared on `reset()`. Default warm cutoffs use `2200 Hz` for *Dayan* finger-pad
skin slap and `700 Hz` for *Bayan* palm thump (configurable via
`set_noise_cutoff_hz`). For **Kanjira**, an additional high-frequency brass
*ghungroo* resonator cluster (`~4.2 kHz - 9.8 kHz`) is excited by the burst
envelope.

## 4. Deterministic *Bol* Parser & *Tala* Renderer

### 4.1 *Bol* Grammar (Zero Regex, Iterative)
Tokens are separated by ASCII whitespace, `,`, or `|` (vibhag bar marker,
preserved as an explicit bar separator or ignored in beat timing with optional
downbeat emphasis after `|`). Rests use `-` (or `.`). Bracketed groups
`[t1 t2 ... tk]` subdivide one beat equally across `k` slots (`1 <= k <= MAX_SUBDIV`),
with iterative stack depth bounded by `MAX_GROUP_DEPTH = 4`. Unclosed brackets,
empty groups `[]`, unknown *bol* syllables, oversized inputs (`> MAX_BOL_BYTES`),
or token overflow (`> MAX_BOL_TOKENS`) fail closed with `PercussionError`.

Supported canonical *bol* syllables (case-insensitive):
- Rest: `-`
- Tabla/Universal: `Dha`, `Dhin`, `Tin`, `Ta`, `Na`, `Tun`, `Te`, `Ti`, `Re`,
  `Ge`, `Ghe`, `Ke`, `Ka`, `Kat`, `Tit`, `Tirakit`
- Mridangam / Pakhawaj / Ghatam / Kanjira extensions: `Tha`, `Thom`, `Nam`,
  `Chapu`, `Gumki`, `Ki`, `Ra`

### 4.2 *Tala* Renderer
`TalaRenderer` pre-computes deterministic sample offsets for every parsed *bol*
at construction or `load_bols` using checked `f64` -> `u64` sample-index math
derived from `tempo_bpm in [20.0, 400.0]` and `sample_rate_hz`. During
`process_sample` and `render_block`, it steps a pre-allocated event cursor and
synthesizes the active instrument with zero heap allocations.
