# indian-wind-bowed-reed (C++)

**IND03 — Indian Wind, Bowed, and Free-Reed Physical Instrument Models** — header-only pure ISO C++17 (zero `<cmath>` / `-lm`) in namespace `ca::indian_wind_bowed_reed`.

Faithful C++17 implementation matching the Rust [`indian-wind-bowed-reed`](../../rust/indian-wind-bowed-reed) and C [`indian-wind-bowed-reed`](../../c/indian-wind-bowed-reed) contracts.

## Instruments

- **Bansuri (`Bansuri`)**: Bamboo side-blown flute with nonlinear air-jet excitation, deterministic `SplitMix64` breath turbulence noise, cylindrical acoustic bore waveguide, and continuous half-hole / finger-hole *meend* plus *gamaka* and *murki* ornaments.
- **Shehnai (`Shehnai`)**: Quadruple-reed conical oboe with pressure-controlled nonlinear reed valve, conical-bore waveguide, nasal/piercing `FormantBank` (`<= 16` filters), and continuous *meend* / *gamaka* / *murki* bends.
- **Harmonium (`Harmonium`)**: Hand-pumped free-reed aerophone with coupled leaky bellows reservoir, single/dual/triple reed bank with reed-beat detune, 22-Shruti and 12-TET tuning support, 4 drone coupler stops, up to `MAX_VOICES = 32` polyphonic voices, and passive wooden cabinet resonance.
- **Sarangi (`Sarangi`)**: Bowed fretless lute with Friedlander/Helmholtz stick-slip bow-string friction, 3 main gut strings with continuous fingernail-slide *meend*, passive body formants, and up to `MAX_TARAF_STRINGS = 36` sympathetic strings coupled passively via bridge admittance `|k| < 1`.

## Security & Zero-CVE Hygiene

- Header-only pure ISO C++17 with zero `<cmath>` / `-lm`, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), and zero heap allocations during `process_sample` / `render_block`.
- Pre-flight pointer, count, capacity, enum domain, and `uintptr_t` byte-range overlap checks before indexing or mutating state.
- Strict FTZ (`SUBNORMAL_THRESHOLD = 1.0e-30`): positive validators reject subnormals `< 1e-30`, and `-0.0` / subnormals are canonicalized to `+0.0`.
- Rule-of-5 (`= default` copy and `noexcept` move) paired with `noexcept` destructors that volatile-zero all stateful audio, bore, delay-line, voice, and sympathetic-string buffers.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
