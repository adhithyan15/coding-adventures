# indian-wind-bowed-reed (C)

**IND03 — Indian Wind, Bowed, and Free-Reed Physical Instrument Models** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`).

Faithful C17 implementation matching the Rust [`indian-wind-bowed-reed`](../../rust/indian-wind-bowed-reed) and C++ [`indian-wind-bowed-reed`](../../cpp/indian-wind-bowed-reed) contracts.

## Instruments

- **Bansuri (`ind03_bansuri_t`)**: Bamboo side-blown flute with nonlinear air-jet excitation, deterministic `SplitMix64` breath turbulence noise, cylindrical acoustic bore waveguide, and continuous half-hole / finger-hole *meend* plus *gamaka* and *murki* ornaments.
- **Shehnai (`ind03_shehnai_t`)**: Quadruple-reed conical oboe with pressure-controlled nonlinear reed valve, conical-bore waveguide, nasal/piercing formant bandpass bank (`<= 16` filters), and continuous *meend* / *gamaka* / *murki* bends.
- **Harmonium (`ind03_harmonium_t`)**: Hand-pumped free-reed aerophone with coupled leaky bellows reservoir, single/dual/triple reed bank with reed-beat detune, 22-Shruti and 12-TET tuning support, 4 drone coupler stops, up to `IND03_MAX_VOICES = 32` polyphonic voices, and passive wooden cabinet resonance.
- **Sarangi (`ind03_sarangi_t`)**: Bowed fretless lute with Friedlander/Helmholtz stick-slip bow-string friction, 3 main gut strings with continuous fingernail-slide *meend*, passive body formants, and up to `IND03_MAX_TARAF_STRINGS = 36` sympathetic strings coupled passively via bridge admittance `|k| < 1`.

## Security & Zero-CVE Hygiene

- Pure ISO C17 with zero `<math.h>` / `-lm`, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), and zero heap allocations during `process_sample` / `render_block`.
- Pre-flight NULL pointer, count, capacity, enum domain, and `uintptr_t` byte-range overlap checks before indexing or mutating state.
- `memset` zero-initialization in all `default_config` functions, canonicalized stored configs, and zero `memcmp` on padded structs.
- Strict FTZ (`IND03_SUBNORMAL_THRESHOLD = 1.0e-30`): positive validators reject subnormals `< 1e-30`, and `-0.0` / subnormals are canonicalized to `+0.0`.
- Volatile zero-on-free (`volatile unsigned char *`) in all `*_destroy(&ptr)` destructors (`*ptr = NULL` idempotently), with leak-free cleanup on error paths.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
