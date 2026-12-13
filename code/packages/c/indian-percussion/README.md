# indian-percussion (C)

**IND04 — Indian Percussion Physical Synthesis & Deterministic Bol/Tala Engine** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`).

Faithful C17 implementation matching the Rust [`indian-percussion`](../../rust/indian-percussion) and C++ [`indian-percussion`](../../cpp/indian-percussion) contracts.

## Features

- **Tabla (`ind_tabla_t`, `ind_dayan_t`, `ind_bayan_t`)**: *syahi*-loaded harmonic modal membrane (`Na`/`Ta`, `Tin`, `Tun`, `Te`/`Ti`, `Re`), bass kettle membrane + coupled Helmholtz cavity + heel-pressure *meend* (`Ge`/`Ghe`, `Ke`/`Ka`, `Kat`), and compound strokes (`Dha`, `Dhin`, `Tit`, `Tirakit`).
- **Mridangam & Pakhawaj (`ind_mridangam_t`, `ind_pakhawaj_t`)**: double-headed barrel drums with *soru*/*syahi* treble harmonics, flour/*atta*-loaded bass pitch-drop modes, *chapu*, *gumki*, *tha*, *nam*, *dhin*, and *thom*.
- **Ghatam (`ind_ghatam_t`)**: baked clay pot with coupled Helmholtz air-cavity resonance, *gumki* aperture modulation, and high-Q ceramic shell partials.
- **Kanjira (`ind_kanjira_t`)**: lizard-skin frame drum with finger-pressure pitch-bend and metallic *ghungroo*/*jingle* burst resonator driven by deterministic `SplitMix64`.
- **Dholak (`ind_dholak_t`)**: folk barrel drum with crisp *chaati* treble membrane and *dugga* bass pitch-bend.
- **Zero-Regex Bol Parser & Tala Renderer (`ind_parse_bols`, `ind_tala_renderer_t`)**: bounded iterative parser (`IND_MAX_BOL_BYTES = 16384`, `IND_MAX_BOL_TOKENS = 2048`, `IND_MAX_SUBDIV = 16`, `IND_MAX_GROUP_DEPTH = 4`) and tempo-locked renderer (`20.0..=400.0` BPM, `IND_MAX_BLOCK_SAMPLES = 4096`) with zero heap allocation on `process_sample` / `render_block`.
- **Zero-CVE & Family-1 hardened**: pre-flight pointer, enum, capacity, and byte-range overlap checks; checked `size_t`/`uint64_t` arithmetic; volatile zero-on-free (`volatile unsigned char *`) with idempotent `NULL`-ing destructors; transactional fail-closed `trigger` / `load_bols` / `set_tempo_bpm`; `memset` + field-by-field equality (no `memcmp` on padded structs); and pure IEEE-754 math helpers.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
