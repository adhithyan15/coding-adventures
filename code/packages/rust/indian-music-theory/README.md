# rust/indian-music-theory

Self-contained, zero-dependency, `#![forbid(unsafe_code)]` Rust implementation of `IND01`: Indian classical music theory, 22-Shruti exact-rational tuning, bounded Scala (`.scl`) parsing, Hindustani *Thaats* & Carnatic *Melakartas*, canonical *Ragas*, *Talas* & *Tihai* solving, microtonal ornament trajectories, and MIDI 1.0 / MPE byte-stream export.

## Features

- **22-Shruti Just Intonation (`shruti`)**: Canonical Bharata/Daniélou/Chandraguptan ratios (`1/1` through `243/128`) with checked `u64`/`u128` rational arithmetic (`gcd_u64`, `checked_mul`, `checked_div`, `normalize_to_octave`) and `Sa` tonic transposition in `[20.0, 2000.0]` Hz.
- **Bounded Scala `.scl` Parser (`scl`)**: Iterative, zero-regex (`CWE-1333`), bounded (`MAX_SCL_BYTES = 65536`, `MAX_SCL_DEGREES = 128`) parser & 22-Shruti exporter.
- **Thaats, Melakartas & Ragas (`raga`)**: All 10 Hindustani *Thaats*, algorithmic & validated 72 Carnatic *Melakartas*, and 17 canonical *Ragas* (*Yaman*, *Bhairav*, *Bhairavi*, *Bhimpalasi*, *Darbari Kanada*, *Malkauns*, *Bageshri*, *Khamaj*, *Todi*, *Kalyani*, *Shankarabharanam*, *Kharaharapriya*, *Mayamalavagowla*, *Mohanam*, *Hamsadhwani*, *Desh*, *Bhoopali*).
- **Talas & Tihai Solver (`tala`)**: 12 canonical *Talas* with *Vibhag*/*Anga*, *Sam*/*Tali*/*Khali*, *Laya*/*Layakari*, and deterministic *Sam*-landing `tihai_solve`.
- **Ornaments & MPE Export (`ornament`, `mpe`)**: Continuous *Meend*, *Gamaka*, *Andolan*, and *Kan-Swar* curves exported to bounded MIDI 1.0 / MPE byte streams (`±48` semitones, 14-bit Pitch Bend, `CC74`, Channel Pressure).

## Example

```rust
use indian_music_theory::{
    configure_lower_zone, encode_midi_messages, export_ornament_note, generate_meend_curve,
    melakarta_info, shruti_ratio, tihai_solve, MeendKind, DEFAULT_MPE_BEND_RANGE_SEMITONES,
};

let antara_ga = shruti_ratio(7)?;
assert_eq!((antara_ga.num, antara_ga.den), (5, 4));

let kalyani = melakarta_info(65)?;
assert_eq!(kalyani.name, "Mechakalyani");

let tihai = tihai_solve(16, 5, 1)?;
assert_eq!(tihai.start_beat, 15);

let curve = generate_meend_curve(0.0, 203.91, 0.25, 8, MeendKind::SmoothCosine)?;
let mut events = configure_lower_zone(4, DEFAULT_MPE_BEND_RANGE_SEMITONES)?;
events.extend(export_ornament_note(1, 60, 100, &curve, DEFAULT_MPE_BEND_RANGE_SEMITONES)?);
let midi_bytes = encode_midi_messages(&events)?;
assert!(!midi_bytes.is_empty());
# Ok::<(), indian_music_theory::MusicTheoryError>(())
```
