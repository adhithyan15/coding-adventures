# coding-adventures-indian-music-theory

Pure Python parity port of `IND01` (`indian-music-theory`): exact-rational 22-Shruti tuning engine, bounded Scala (`.scl`) scale parser/exporter, 10 Hindustani *Thaats*, algorithmic 72 Carnatic *Melakartas*, canonical *Ragas*, *Tala* engine and deterministic *Tihai* solver, microtonal ornament curves, and MIDI 1.0 / MPE byte stream exporter.

## Features

- **Exact-Rational 22-Shruti Engine (`shruti`)**: Canonical 22-Shruti just-intonation ratios (`RationalRatio`) with iterative Euclidean GCD reduction (`gcd_u64`, `gcd_u128`), `u64`/`u128`-checked rational multiplication/division, octave folding into `[1/1, 2/1)`, cents conversion, and `Sa` tonic transposition bounded to `[20.0, 2000.0]` Hz.
- **Bounded Scala (`.scl`) Parser (`scl`)**: Iterative, zero-regex (**CWE-1333**) `.scl` parser (`MAX_SCL_BYTES = 65_536`, `MAX_SCL_DEGREES = 128`, `MAX_SCL_CENTS = 12_000.0`) supporting rational (`p`, `p/q`) and cent (`c.d`) intervals plus `export_22_shruti_scl()`.
- **Hindustani *Thaats*, 72 Carnatic *Melakartas*, & Canonical *Ragas* (`raga`)**: All 10 Hindustani *Thaats*, algorithmic 72 *Melakarta* generator (`melakarta_swaras`, `melakarta_info`) with 12 *Chakras*, and 17 canonical *Ragas* complete with *Aroha*, *Avaroha*, *Vadi*, *Samvadi*, *Pakad*, and per-swara 22-Shruti assignments.
- ***Tala* Engine & Deterministic *Tihai* Solver (`tala`)**: 12 canonical Hindustani and Carnatic *Talas*, *Laya*/*Layakari* tempo multipliers, deterministic *Sam*-landing `tihai_solve`, and bounded `find_tihai_candidates`.
- **Microtonal Ornament Curves (`ornament`)**: Continuous *Meend*, *Gamaka* (*Kampita*), *Andolan*, and *Kan-Swar* pitch-bend and expression (`CC74`, pressure) curves (`MAX_CURVE_POINTS = 65_536`).
- **MIDI 1.0 / MPE Exporter (`mpe`)**: Warrant-bound 14-bit pitch-bend scaling (`mpe_pitch_bend_14bit`, default `±48` semitones), Lower-Zone configuration (`configure_lower_zone`), ornament note export (`export_ornament_note`), and bounded MIDI byte stream encoding (`encode_midi_messages`, `MAX_MPE_EVENTS = 65_536`, `MAX_MPE_BYTES = 1_048_576`).
- **Zero-CVE Pure Computation**: Zero third-party runtime dependencies, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), explicit `u8`/`u64`/`i64` bounds (**CWE-190**), FTZ (`1.0e-30`) denormal flushing after range checks, and `capabilities: []`.

## Usage

```python
from indian_music_theory import (
    DEFAULT_MPE_BEND_RANGE_SEMITONES,
    MeendKind,
    RagaId,
    encode_midi_messages,
    export_ornament_note,
    generate_meend_curve,
    get_raga,
    melakarta_swaras,
    shruti_ratio,
    tihai_solve,
)

pa = shruti_ratio(13)  # RationalRatio(num=3, den=2)
mela = melakarta_swaras(29)  # Dheerasankarabharanam
plan = tihai_solve(16, 5, 1)  # total_span=17, cycles_spanned=2, start_beat=15

yaman = get_raga(RagaId.YAMAN)
freqs = yaman.aroha_frequencies_hz(261.625_565_300_598_6)

curve = generate_meend_curve(0.0, 203.91, 0.25, 16, MeendKind.SMOOTH_COSINE)
events = export_ornament_note(1, 60, 100, curve, DEFAULT_MPE_BEND_RANGE_SEMITONES)
midi_bytes = encode_midi_messages(events)
```
