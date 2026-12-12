# IND01: Indian Classical Music Theory, 22-Shruti Tuning, Raga, Tala, and MPE Expression

## 1. Overview

`IND01` specifies the `indian-music-theory` Rust crate (`code/packages/rust/indian-music-theory/`), a **self-contained, zero-dependency, `#![forbid(unsafe_code)]`** library providing exact mathematical models of Hindustani and Carnatic classical music theory along with continuous microtonal ornament synthesis and MIDI Polyphonic Expression (MPE) export.

### Scope and Capabilities

1. **Exact-Rational 22-Shruti & Just Intonation Engine (`shruti`)**:
   - Canonical 22-Shruti ratio system (Bharata / Daniélou / Chandraguptan just intonation ratios) using exact checked `u64`/`u128` rational arithmetic (`p/q` reduced via iterative Euclidean `gcd`).
   - Rational multiplication, division, inversion, octave reduction into `[1/1, 2/1)`, cents conversion, and `Sa` tonic transposition bounded to `[20.0, 2000.0]` Hz.
2. **Bounded Scala (`.scl`) Scale Parser (`scl`)**:
   - Iterative, zero-regex (`CWE-1333`), bounded (`MAX_SCL_BYTES = 65536`, `MAX_SCL_DEGREES = 128`) parser supporting exact integer/fraction ratios (`p`, `p/q`) and cent values (`c.d`), rejecting zero denominators, arithmetic overflow, non-finite floats, negative/zero intervals, and degree-count mismatches.
3. **Hindustani *Thaat* (10), Carnatic *Melakarta* (72), & Canonical Ragas (`raga`)**:
   - All 10 Hindustani *Thaats* (*Bilawal*, *Kalyan*, *Khamaj*, *Bhairav*, *Poorvi*, *Marwa*, *Kafi*, *Asavari*, *Bhairavi*, *Todi*).
   - Algorithmic and validated 72-Carnatic *Melakarta* generator (`1..=72`) with Chakra names (`1..=12`) and valid *Swara* combinations (`R1/R2/R3 <= G1/G2/G3`, `D1/D2/D3 <= N1/N2/N3`, `M1/M2`).
   - Canonical Hindustani and Carnatic *Ragas* (*Yaman*, *Bhairav*, *Bhairavi*, *Bhimpalasi*, *Darbari Kanada*, *Malkauns*, *Bageshri*, *Khamaj*, *Todi*, *Kalyani*, *Shankarabharanam*, *Kharaharapriya*, *Mayamalavagowla*, *Mohanam*, *Hamsadhwani*) complete with *Aroha*, *Avaroha*, *Vadi*, *Samvadi*, *Pakad*, and per-swara *Shruti* microtonal assignments.
4. ***Tala* Engine & Deterministic *Tihai* Solver (`tala`)**:
   - Canonical Hindustani & Carnatic *Talas* (*Teental* 16, *Ektaal* 12, *Jhaptaal* 10, *Rupak* 7, *Dadra* 6, *Keherwa* 8, *Ada Chautaal* 14, *Dhamar* 14, *Adi Tala* 8, *Rupaka* 3, *Misra Chapu* 7, *Khanda Chapu* 5) with *Vibhag*/*Anga* divisions, *Sam*, *Tali*, *Khali* markers, *Laya* (*Vilambit*/*Madhya*/*Drut*), and *Layakari* rational speed multipliers (*Barabar*, *Dugun*, *Tigun*, *Chaugun*, *Aadi*, *Kuadi*, *Biadi*).
   - Deterministic *Tihai* solver (`tihai_solve`) computing cycle counts and exact *Sam*-landing starting beats with checked `u64` arithmetic, plus automatic `(palla, dam)` enumeration.
5. **Microtonal Ornament Curves (`ornament`) & MPE Exporter (`mpe`)**:
   - Bounded, deterministic pitch-bend and expression curve generators for *Meend* (continuous glide), *Gamaka*/*Kampita* (periodic oscillation), *Andolan* (slow microtonal vibrato), and *Kan-Swar* (grace-note deflection).
   - Self-contained MIDI 1.0 / MPE byte stream exporter emitting Master/Member channel Note-On, 14-bit Pitch Bend (`0xE0..0xEF`, calibrated to `±48` semitones by default), CC74 Slide/Timbre, Channel Pressure, and Note-Off with bounded output capacity (`CWE-400`).

---

## 2. Security, Safety & Verification Guarantees (`VER01` / `VER04h` / `VER15`)

- **Memory Safety**: `#![forbid(unsafe_code)]` across the entire crate.
- **Zero External Dependencies**: Only Rust `std` is used at runtime; `required_capabilities.json` declares `capabilities: []` (pure computation, zero I/O, network, filesystem, environment, or threading).
- **No Regexes (`CWE-1333`)**: All parsing (`.scl`) uses deterministic byte/char scanning.
- **No Unbounded Recursion (`CWE-674`)**: `gcd`, `.scl` parsing, Melakarta generation, Tihai solving, and curve/MPE serialization are strictly iterative.
- **Checked Arithmetic (`CWE-190`)**: All rational operations (`num`, `den` in `u64` via `u128` intermediates), Tihai beat arithmetic, and 14-bit MPE pitch-bend scaling use checked integer operations.
- **Resource & Input Bounds (`CWE-20`, `CWE-400`)**:
  - `MIN_SA_HZ = 20.0`, `MAX_SA_HZ = 2000.0` (must be finite)
  - `MAX_SCL_BYTES = 65_536` (64 KiB)
  - `MAX_SCL_DEGREES = 128`
  - `MAX_TALA_BEATS = 1_000_000`
  - `MAX_TIHAI_BEATS = 1_000_000`
  - `MAX_CURVE_POINTS = 65_536`
  - `MAX_MPE_EVENTS = 65_536`, `MAX_MPE_BYTES = 1_048_576` (1 MiB)
  - `MAX_ERROR_MESSAGE_BYTES = 256` (O(1) bounded error strings)

---

## 3. Canonical 22-Shruti Rational Table

Each Shruti index $i \in \{0, \dots, 21\}$ maps to an irreducible ratio $p/q \in [1/1, 2/1)$:

| Index | Swara / Shruti Name | Ratio ($p/q$) | Approx. Cents |
|---:|---|---:|---:|
| 0 | Shadja (*Sa*) | `1/1` | 0.000 |
| 1 | Ekashruti Rishabh (*r1*) | `256/243` | 90.225 |
| 2 | Dvishruti Rishabh (*r2*) | `16/15` | 111.731 |
| 3 | Trishruti Rishabh (*R1*) | `10/9` | 182.404 |
| 4 | Chatushruti Rishabh (*R2*) | `9/8` | 203.910 |
| 5 | Ekashruti Gandhar (*g1*) | `32/27` | 294.135 |
| 6 | Sadharana Gandhar (*g2*) | `6/5` | 315.641 |
| 7 | Antara Gandhar (*G1*) | `5/4` | 386.314 |
| 8 | Chyuta Madhyama Gandhar (*G2*) | `81/64` | 407.820 |
| 9 | Shuddha Madhyama (*M1*) | `4/3` | 498.045 |
| 10 | Ekashruti Madhyama (*M2*) | `27/20` | 519.551 |
| 11 | Prati Madhyama (*m1*) | `45/32` | 590.224 |
| 12 | Tivra Madhyama (*m2*) | `729/512` | 611.730 |
| 13 | Panchama (*Pa*) | `3/2` | 701.955 |
| 14 | Ekashruti Dhaivat (*d1*) | `128/81` | 792.180 |
| 15 | Dvishruti Dhaivat (*d2*) | `8/5` | 813.686 |
| 16 | Trishruti Dhaivat (*D1*) | `5/3` | 884.359 |
| 17 | Chatushruti Dhaivat (*D2*) | `27/16` | 905.865 |
| 18 | Kaishiki Nishad (*n1*) | `16/9` | 996.090 |
| 19 | Komal Nishad (*n2*) | `9/5` | 1017.596 |
| 20 | Kakali Nishad (*N1*) | `15/8` | 1088.269 |
| 21 | Chyuta Shadja Nishad (*N2*) | `243/128` | 1109.775 |

### Exact Rational Arithmetic Rules

1. Every `RationalRatio { num: u64, den: u64 }` is reduced by `gcd(num, den)` upon construction and maintains `num > 0`, `den > 0`.
2. Multiplication `(a/b) * (c/d)`: reduce cross-terms `(a/gcd(a,d)) * (c/gcd(b,c))` / `((b/gcd(b,c)) * (d/gcd(a,d)))` in `u128`, then verify result fits in `u64`.
3. Octave normalization: iteratively multiply `num` by `2` (while `< den`) or `den` by `2` (while `num >= 2 * den`) in `u128`, reduce by `gcd`, and verify `u64` bounds.
4. Frequency calculation: `freq_hz = sa_hz * (num as f64) / (den as f64) * 2f64.powi(octave_shift)` where `sa_hz` is finite in `[20.0, 2000.0]` and `octave_shift` is bounded to `[-8, 8]`.

---

## 4. Bounded Scala (`.scl`) Format Contract

A `.scl` document is parsed iteratively line-by-line from `&str` (max `65_536` bytes):

1. Lines starting with `!` (after optional leading ASCII whitespace) are comments and ignored.
2. The first non-comment line is the scale description (retained as `String`, bounded).
3. The second non-comment line is the degree count $N \in [0, 128]$ (ASCII unsigned integer).
4. Exactly $N$ non-comment pitch lines follow:
   - Inline `!` comments and trailing whitespace on pitch lines are stripped.
   - **Cents** (contains `.`): parsed as finite `f64` cents $> 0.0$ and $\le 12000.0$ (rejecting `NaN`, `Inf`, negative, or zero).
   - **Ratio** (`p/q` or integer `p`): `p > q > 0` parsed as `u64` and reduced to canonical `RationalRatio` (strictly greater than `1/1`, i.e., `> 0` cents).
5. Extra non-comment lines after $N$ degrees or fewer than $N$ lines return `MusicTheoryError::InvalidScale`.

---

## 5. Carnatic 72-Melakarta & Hindustani 10-Thaat Equations

For Melakarta number $k \in \{1, \dots, 72\}$:

- Zero-based index $z = k - 1 \in \{0, \dots, 71\}$.
- **Madhyama**: $m = 1$ (*Suddha*) if $z < 36$, else $m = 2$ (*Prati*).
- **Chakra**: $c = \lfloor z / 6 \rfloor \in \{0, \dots, 11\}$ (1-based chakra $c + 1$).
- **Purvanga `(R, G)` index**: $p = (z \bmod 36) / 6 \in \{0, \dots, 5\}$:
  - $0 \mapsto (R_1, G_1)$, $1 \mapsto (R_1, G_2)$, $2 \mapsto (R_1, G_3)$, $3 \mapsto (R_2, G_2)$, $4 \mapsto (R_2, G_3)$, $5 \mapsto (R_3, G_3)$.
  - Invariant: $R \le G$ holds for all 72 Melakartas.
- **Uttaranga `(D, N)` index**: $u = z \bmod 6 \in \{0, \dots, 5\}$:
  - $0 \mapsto (D_1, N_1)$, $1 \mapsto (D_1, N_2)$, $2 \mapsto (D_1, N_3)$, $3 \mapsto (D_2, N_2)$, $4 \mapsto (D_2, N_3)$, $5 \mapsto (D_3, N_3)$.
  - Invariant: $D \le N$ holds for all 72 Melakartas.

---

## 6. Deterministic Tihai Solver

Given `total_beats` $T \in [1, 10^6]$, `phrase_beats` $P \in [1, 10^6]$, and `gap_beats` $G \in [0, 10^6]$:

$$\text{total\_span} = 3P + 2G$$

$$\text{cycles\_spanned} = \left\lceil \frac{\text{total\_span}}{T} \right\rceil = \frac{\text{total\_span} + T - 1}{T}$$

$$\text{cycle\_total} = \text{cycles\_spanned} \cdot T$$

$$\text{start\_beat} = (\text{cycle\_total} - \text{total\_span}) \bmod T$$

Invariant: $(\text{start\_beat} + \text{total\_span}) \bmod T = 0$, guaranteeing exact arrival on *Sam* (beat `0` of the concluding cycle).

---

## 7. MPE Pitch-Bend Calibration Contract

For a microtonal offset `cents` (in integer cents or integer centi-cents) and bend range $B \in [1, 96]$ semitones (MPE default $B = 48$):

- Maximum excursion: $M = 100 \cdot B$ cents (default $4800$ cents).
- Checked integer conversion (`mpe_pitch_bend_14bit(cents: i64, bend_range_semitones: u8) -> Result<u16, MusicTheoryError>`):
  - Rejects $B = 0$ or $B > 96$, and rejects $|\text{cents}| > M$.
  - Maps $\text{cents} \in [-M, +M]$ linearly around center `8192`:
    - $\text{delta} = \lfloor (\text{cents} \cdot 8192) / M \rfloor$ (truncated toward zero via integer division, or checked `div` in Warrant).
    - $\text{raw} = 8192 + \text{delta}$, clamped to `[0, 16383]`.
  - Encodes as 14-bit MIDI pitch bend message: `[0xE0 | member_channel, (bend & 0x7F) as u8, ((bend >> 7) & 0x7F) as u8]`.

---

## 8. Warrant Contract (`indian-music-theory.warrant`)

The Warrant v1 specification (`code/specs/indian-music-theory.warrant`, byte-identical to `code/packages/rust/indian-music-theory/indian-music-theory.warrant`) binds four core pure integer/record operations:

1. `shruti_ratio(index: U8) -> Result<RationalRatio, MusicTheoryError>`
2. `melakarta_swaras(number: U8) -> Result<MelakartaSwaras, MusicTheoryError>`
3. `tihai_solve(total_beats: U64, phrase_beats: U64, gap_beats: U64) -> Result<TihaiPlan, MusicTheoryError>`
4. `mpe_pitch_bend_14bit(cents: I64, bend_range_semitones: U8) -> Result<PitchBend14, MusicTheoryError>` (bound to `mpe_pitch_bend_14bit_record`, alongside scalar `mpe_pitch_bend_14bit`)

All operands are labeled `public` (no cryptographic secrets), negative controls verify fault injection (`field-flip`, `field-flip-last`, `flip-result-bit`, `ok-as-err`, `missing-error`), and the committed `warrant-corpus-v2` fixture lives in `code/specs/fixtures/indian-music-theory-warrant-v2/`.
