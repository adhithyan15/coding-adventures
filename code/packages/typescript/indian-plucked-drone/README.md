# @coding-adventures/indian-plucked-drone

Pure, deterministic, zero-dependency physical/waveguide models for Indian classical plucked and drone instruments (`IND02`) in TypeScript (`Float64Array`).

## Features

- **Passive *Jawari* Curved Bridge (`JawariBridge`)**: Asymmetric grazing reflection (`|R_jawari| <= 1.0`), time-varying orthogonal allpass formant dispersion, and *jiva* cotton-thread buzz.
- **Sympathetic *Taraf* Bank (`TarafBank`)**: Up to `MAX_TARAF_STRINGS = 16` high-Q waveguides coupled passively via bridge admittance `|k| < 1.0`.
- **Tanpura (`TanpuraSynth`)**: 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*, *Ni-Sa-Sa-Sa*), 5-string, and custom cyclic drone up to `MAX_STRINGS = 32`.
- **Sitar (`SitarSynth`)**: Main *baj* string with continuous *meend* (`0..=700` cents), *chikari* drones, and 11–13 *taraf* sympathetic strings.
- **Sarod (`SarodSynth`)**: Fretless *baj* waveguide with *java* plectrum transient, *chikari*, *taraf*, and warm *chamra* body resonance.
- **Rudra / Saraswati Veena (`VeenaSynth`)**: *Gamaka*/*kampita* deflection modulation and hollow *tumbi* modal body (`<= MAX_MODES = 32`).
- **Santoor (`SantoorSynth`)**: Multi-course hammered zither (`<= MAX_STRINGS = 32`) with dual-strike *mezrab* excitation, short bright decay, and course detune shimmer.

## Usage

```ts
import {
  SitarSynth,
  TanpuraSynth,
  defaultTanpuraConfig,
  yaman11SitarConfig,
} from "@coding-adventures/indian-plucked-drone";

const tanpura = new TanpuraSynth(48_000, defaultTanpuraConfig());
const sitar = new SitarSynth(48_000, yaman11SitarConfig(261.63));
sitar.pluckBaj(261.63, 0.85, 0.14);
sitar.setMeendCents(200.0);

const buf = new Float64Array(512);
tanpura.renderBlock(buf);
sitar.renderBlock(buf);
```

## Security & Hardening

- Zero runtime dependencies (`dependencies: {}`) and empty `required_capabilities.json` (`[]`).
- ES2022 `#private` runtime encapsulation, `Object.freeze` on exported enums/snapshots, and `readOwn` (`Object.prototype.hasOwnProperty.call`) against CWE-1321 prototype pollution.
- Strict `Float64Array` validation with aliasing/overlap checks, pre-FTZ raw numeric bounds checks, CWE-400 resource caps, zero recursion (CWE-674), zero regular expressions (CWE-1333), and transactional fail-closed atomicity on error.
