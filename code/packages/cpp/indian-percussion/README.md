# indian-percussion (C++)

**IND04 — Indian Percussion Physical Synthesis & Deterministic Bol/Tala Engine** — header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) in namespace `ca::indian_percussion`.

Faithful C++17 implementation matching the Rust [`indian-percussion`](../../rust/indian-percussion) and C [`indian-percussion`](../../c/indian-percussion) contracts.

## Features

- **Tabla (`Tabla`, `Dayan`, `Bayan`)**: *syahi*-loaded harmonic modal membrane (`Na`/`Ta`, `Tin`, `Tun`, `Te`/`Ti`, `Re`), bass kettle membrane + coupled Helmholtz cavity + heel-pressure *meend* (`Ge`/`Ghe`, `Ke`/`Ka`, `Kat`), and compound strokes (`Dha`, `Dhin`, `Tit`, `Tirakit`).
- **Mridangam & Pakhawaj (`Mridangam`, `Pakhawaj`)**: double-headed barrel drums with *soru*/*syahi* treble harmonics, flour/*atta*-loaded bass pitch-drop modes, *chapu*, *gumki*, *tha*, *nam*, *dhin*, and *thom*.
- **Ghatam (`Ghatam`)**: baked clay pot with coupled Helmholtz air-cavity resonance, *gumki* aperture modulation, and high-Q ceramic shell partials.
- **Kanjira (`Kanjira`)**: lizard-skin frame drum with finger-pressure pitch-bend and metallic *ghungroo*/*jingle* burst resonator driven by deterministic `SplitMix64`.
- **Dholak (`Dholak`)**: folk barrel drum with crisp *chaati* treble membrane and *dugga* bass pitch-bend.
- **Zero-Regex Bol Parser & Tala Renderer (`parse_bols`, `TalaRenderer`)**: bounded iterative parser (`MAX_BOL_BYTES = 16384`, `MAX_BOL_TOKENS = 2048`, `MAX_SUBDIV = 16`, `MAX_GROUP_DEPTH = 4`) and tempo-locked renderer (`20.0..=400.0` BPM, `MAX_BLOCK_SAMPLES = 4096`) with zero heap allocation on `process_sample` / `render_block`.
- **Zero-CVE & Family-1 hardened**: pre-flight pointer, enum, capacity, and byte-range overlap checks; checked `std::size_t`/`std::uint64_t` arithmetic; volatile zero-on-free (`volatile unsigned char*`) `noexcept` destructors paired with `= default` Rule-of-5; transactional fail-closed atomicity; field-by-field equality (zero `memcmp` on padded structs); and pure IEEE-754 math helpers.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
