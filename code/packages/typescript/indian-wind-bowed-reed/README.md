# @coding-adventures/indian-wind-bowed-reed

Pure, deterministic, zero-dependency physical, formant, and waveguide models for four expressive Indian instruments (`IND03`) in TypeScript (`Float64Array`):

- **Bansuri (`Bansuri`)**: Bamboo side-blown flute with nonlinear air-jet excitation, deterministic `SplitMix64` breath turbulence noise, cylindrical acoustic bore waveguide, and continuous half-hole *meend* plus *gamaka* / *murki* ornaments.
- **Shehnai (`Shehnai`)**: Quadruple-reed conical oboe with pressure-controlled nonlinear reed valve, conical-bore waveguide, nasal/piercing formant bandpass bank (`<= MAX_FORMANTS = 16`), and continuous *meend* / *gamaka* / *murki*.
- **Harmonium (`Harmonium`)**: Indian hand-pumped free-reed aerophone with coupled leaky bellows reservoir, single/dual/triple reed banks with reed-beat detune, 22-Shruti (`SHRUTI_22_RATIOS`) and 12-TET tuning, 4 drone coupler stops, up to `MAX_VOICES = 32` polyphonic voices, and passive wooden box formants.
- **Sarangi (`Sarangi`)**: Bowed fretless lute with Friedlander/Helmholtz stick-slip bow-string friction, 3 main gut strings with continuous fingernail-slide *meend*, passive skin/wood body formants, and up to `MAX_TARAF_STRINGS = 36` sympathetic *taraf* strings coupled passively via bridge admittance `|k| < 1`.

## Usage

```ts
import {
  Bansuri,
  defaultBansuriConfig,
  Harmonium,
  defaultHarmoniumConfig,
  TuningSystem,
} from "@coding-adventures/indian-wind-bowed-reed";

const bansuri = new Bansuri(defaultBansuriConfig(48_000));
bansuri.setMeendCents(200);
const out = new Float64Array(512);
bansuri.renderBlock(out);

const harmonium = new Harmonium(defaultHarmoniumConfig(48_000));
harmonium.setTuning(TuningSystem.Shruti22);
harmonium.pumpBellows(1.0);
harmonium.noteOn(0, 0, 0.9);
harmonium.renderBlock(out);
```

## Security & Hardening

- Zero runtime dependencies (`dependencies: {}`) and empty `required_capabilities.json` (`[]`).
- ES2022 `#private` encapsulation, frozen value objects/enums, and `readOwn` (`Object.prototype.hasOwnProperty.call`) plain-object guards (`CWE-1321`).
- Strict genuine `Float64Array` checks, pre-FTZ raw bounds checks, `Number.isFinite` / `Number.isSafeInteger` validation, CWE-400 resource caps, zero recursion (`CWE-674`), zero regular expressions (`CWE-1333`), and transactional fail-closed atomicity.
