# indian-music-theory (C)

**IND01 — Indian Classical Music Theory, 22-Shruti Tuning, Raga, Tala, and MPE Expression** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`).

Faithful C17 implementation matching the Rust [`indian-music-theory`](../../rust/indian-music-theory) and C++ [`indian-music-theory`](../../cpp/indian-music-theory) contracts (`IND01`, `indian-music-theory.warrant`).

## Features

- **Exact-Rational 22-Shruti Engine (`imt_rational_ratio_t`, `imt_shruti_ratio`)**: Canonical 22-Shruti just-intonation ratios using exact checked `uint64_t` / portable 128-bit (`imt_u128_t`) arithmetic and iterative Euclidean GCD reduction, octave normalization into `[1/1, 2/1)`, pure IEEE-754 cents conversion, and tonic *Sa* transposition bounded to `[20.0, 2000.0]` Hz.
- **Bounded Scala (`.scl`) Parser & Exporter (`imt_parse_scl`, `imt_export_22_shruti_scl`)**: Iterative, zero-regex (`CWE-1333`), bounded (`MAX_SCL_BYTES = 65536`, `MAX_SCL_DEGREES = 128`) parser supporting integer/fraction ratios (`p`, `p/q`) and decimal cents (`c.d`), rejecting zero/negative/subnormal/non-finite intervals and degree mismatches.
- **10 Hindustani *Thaats*, 72 Carnatic *Melakartas*, & 17 Canonical *Ragas***: Full *Thaat* definitions, algorithmic `1..=72` *Melakarta* generator (`R <= G`, `D <= N`), and 17 canonical *Ragas* with *Aroha*, *Avaroha*, *Vadi*, *Samvadi*, *Pakad*, and per-swara *Shruti* indices.
- ***Tala* Engine & Deterministic *Tihai* Solver (`imt_get_tala`, `imt_tihai_solve`, `imt_find_tihai_candidates`)**: 12 canonical Hindustani & Carnatic *Talas* with *Vibhag*/*Anga* divisions, *Sam*/*Tali*/*Khali* markers, *Laya* & *Layakari* rational multipliers, and exact *Sam*-landing *Tihai* solver.
- **Microtonal Ornament Curves & MIDI 1.0 / MPE Exporter**: Continuous *Meend*, *Gamaka*, *Andolan*, and *Kan-Swar* pitch/expression trajectory generators and bounded MIDI 1.0 / MPE byte-stream encoder (`±48` semitone default, up to `±96`, `CC74`, Channel Pressure).
- **Zero-CVE Hardened**: Pre-flight pointer/enum/bounds/overlap checks, checked integer math, pure IEEE-754 transcendentals (zero `<math.h>` / `-lm`), volatile zero-on-free (`volatile unsigned char *`) with `NULL`-ing destructors, and `-Wframe-larger-than=16384` stack hygiene.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
