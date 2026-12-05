# coding-adventures-indian-wind-bowed-reed

Pure Python parity port of `IND03` (`indian-wind-bowed-reed`): physical, formant, and waveguide models for four expressive Indian classical and folk acoustic instruments.

## Features

- **Bansuri (`Bansuri`, `BansuriConfig`)**: North/South Indian bamboo side-blown flute combining an embouchure air-jet delay line, nonlinear jet deflection, deterministic `SplitMix64` breath turbulence noise, cylindrical acoustic bore waveguide with passive `OnePoleLoss` and `DcBlocker`, and continuous half-hole *meend*, *gamaka*, and *murki* ornaments.
- **Shehnai (`Shehnai`, `ShehnaiConfig`)**: Quadruple-reed conical oboe combining a pressure-controlled nonlinear reed valve, conical-bore waveguide with bell radiation emphasis, configurable nasal/piercing formant bandpass bank (`<= MAX_FORMANTS = 16`), and continuous *meend*, *gamaka*, and *murki*.
- **Harmonium (`Harmonium`, `HarmoniumConfig`)**: Hand-pumped free-reed aerophone with a coupled leaky bellows pressure reservoir, switchable **22-Shruti** (`TuningSystem.SHRUTI_22`) and **12-TET** (`TuningSystem.TWELVE_TET`) tuning, up to `MAX_VOICES = 32` polyphonic voices, `Single`/`Dual`/`Triple` free-reed banks with detune and octave coupler, up to `MAX_DRONE_STOPS = 4` drone stops, and a passive wooden cabinet `FormantBank`.
- **Sarangi (`Sarangi`, `SarangiConfig`)**: Bowed fretless lute with Friedlander/Helmholtz stick-slip bow-string friction across 3 main gut strings (*Baaj*, *Madhyam*, *Kharaj*), continuous fingernail-slide *meend*, passive scattering bridge junction (`|k| < 1`), up to `MAX_TARAF_STRINGS = 36` sympathetic *taraf* strings, and a passive skin-and-wood body `FormantBank`.
- **Zero-CVE Pure Computation**: Pure Python stdlib only, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), strict `bool`/huge-int/`NaN`/`±Inf`/subnormal validation, FTZ (`1.0e-30`) canonicalization, finiteness checks before `tanh`, and `capabilities: []`.

## Usage

```python
from indian_wind_bowed_reed import (
    Bansuri,
    BansuriConfig,
    Harmonium,
    HarmoniumConfig,
    Sarangi,
    SarangiConfig,
    Shehnai,
    ShehnaiConfig,
)

bansuri = Bansuri(BansuriConfig.default_for(48_000.0))
block = [0.0] * 512
bansuri.render_block(block)

shehnai = Shehnai(ShehnaiConfig.default_for(48_000.0))
shehnai.render_block(block)

harmonium = Harmonium(HarmoniumConfig.default_for(48_000.0))
harmonium.pump_bellows(1.0)
harmonium.note_on(0, 0, 0.9)
harmonium.render_block(block)

sarangi = Sarangi(SarangiConfig.default_for(48_000.0))
sarangi.render_block(block)
```
