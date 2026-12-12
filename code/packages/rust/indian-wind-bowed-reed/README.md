# indian-wind-bowed-reed

Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency physical, formant, and waveguide models for Indian wind, bowed, and free-reed instruments (`IND03`).

## Instruments

- **Bansuri (`Bansuri`)**: Bamboo side-blown flute with nonlinear air-jet excitation, deterministic `SplitMix64` breath turbulence noise, cylindrical acoustic bore waveguide, and continuous half-hole / finger-hole *meend* plus *gamaka* and *murki* ornaments.
- **Shehnai (`Shehnai`)**: Quadruple-reed conical oboe with pressure-controlled nonlinear reed valve, conical-bore waveguide, nasal/piercing `FormantBank` (`<= 16` filters), and continuous *meend* / *gamaka* bends.
- **Harmonium (`Harmonium`)**: Hand-pumped free-reed aerophone with coupled leaky bellows reservoir, single/dual/triple reed bank with subtle reed-beat detune, 22-Shruti and 12-TET tuning support, 4 drone coupler stops, up to `MAX_VOICES = 32` voices, and passive wooden box resonance.
- **Sarangi (`Sarangi`)**: Bowed fretless lute with Friedlander/Helmholtz stick-slip bow-string friction, 3 main gut strings with continuous fingernail-slide *meend*, passive body formants, and up to `MAX_TARAF_STRINGS = 36` sympathetic strings coupled passively via bridge admittance `|k| < 1`.

## Security & Real-Time Audio Guarantees

- `#![forbid(unsafe_code)]`, zero third-party crate dependencies (`std` only), zero regexes (**CWE-1333**), zero recursion (**CWE-674**), zero heap allocations on `process_sample` / `render_block`.
- Strict FTZ (`SUBNORMAL_THRESHOLD = 1.0e-30`): positive validators reject subnormals `< 1e-30`, and `-0.0` / subnormals are canonicalized to `+0.0` across configs and DSP registers.
- Transactional fail-closed validation across all constructors and setters.
- Bounds: `sample_rate in [8000.0, 384000.0]`, `MAX_TARAF_STRINGS = 36`, `MAX_VOICES = 32`, `MAX_BLOCK_SAMPLES = 4096`, `MAX_FORMANTS = 16`, passive poles `|p| < 1`, passive bridge coupling `|k| < 1`.

## Verification

```bash
cargo clippy --locked -p indian-wind-bowed-reed --all-targets -- -D warnings
cargo test --locked -p indian-wind-bowed-reed
```
