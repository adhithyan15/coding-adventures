# indian-music-theory (C++)

**IND01 — Indian Classical Music Theory, 22-Shruti Tuning, Raga, Tala, and MPE Expression** — header-only pure ISO C++17 (`ca::indian_music_theory`, zero `<cmath>` / `-lm`).

Faithful C++17 implementation matching the Rust [`indian-music-theory`](../../rust/indian-music-theory) and C [`indian-music-theory`](../../c/indian-music-theory) contracts (`IND01`, `indian-music-theory.warrant`).

## Features

- **Exact-Rational 22-Shruti Engine (`RationalRatio`, `shruti_ratio`)**: Canonical 22-Shruti just-intonation ratios using checked `std::uint64_t` / portable `U128` arithmetic and iterative Euclidean GCD reduction, octave normalization into `[1/1, 2/1)`, pure IEEE-754 cents conversion, and tonic *Sa* transposition bounded to `[20.0, 2000.0]` Hz.
- **Bounded Scala (`.scl`) Parser & Exporter (`parse_scl`, `export_22_shruti_scl`, `ScalaScale`)**: Iterative, zero-regex (`CWE-1333`), bounded (`MAX_SCL_BYTES = 65536`, `MAX_SCL_DEGREES = 128`) parser supporting integer/fraction ratios (`p`, `p/q`) and decimal cents (`c.d`), rejecting zero/negative/subnormal/non-finite intervals and degree mismatches.
- **10 Hindustani *Thaats*, 72 Carnatic *Melakartas*, & 17 Canonical *Ragas***: Full *Thaat* definitions, algorithmic `1..=72` *Melakarta* generator (`R <= G`, `D <= N`), and 17 canonical *Ragas* with *Aroha*, *Avaroha*, *Vadi*, *Samvadi*, *Pakad*, and per-swara *Shruti* indices.
- ***Tala* Engine & Deterministic *Tihai* Solver (`get_tala`, `tihai_solve`, `find_tihai_candidates`)**: 12 canonical Hindustani & Carnatic *Talas* with *Vibhag*/*Anga* divisions, *Sam*/*Tali*/*Khali* markers, *Laya* & *Layakari* rational multipliers, and exact *Sam*-landing *Tihai* solver.
- **Microtonal Ornament Curves & MIDI 1.0 / MPE Exporter**: Continuous *Meend*, *Gamaka*, *Andolan*, and *Kan-Swar* pitch/expression trajectory generators and bounded MIDI 1.0 / MPE byte-stream encoder (`±48` semitone default, up to `±96`, `CC74`, Channel Pressure).
- **Zero-CVE Hardened**: Header-only `ca::indian_music_theory` with zero `<cmath>`, zero regex, zero recursion, checked arithmetic, subnormal `< 1.0e-30` rejection & FTZ/`-0.0` canonicalization, Rule-of-5 `= default` copy/move with `noexcept` volatile zero-on-free destructors, and `-Wframe-larger-than=16384` stack hygiene.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
