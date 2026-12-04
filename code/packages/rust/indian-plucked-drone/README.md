# indian-plucked-drone

Pure, deterministic, `#![forbid(unsafe_code)]` physical/waveguide models for Indian
classical plucked and drone instruments (`IND02`):

- **Passive *Jawari* Curved Bridge** (`JawariBridge`): Asymmetric grazing
  reflection (`|R_jawari| <= 1.0`), time-varying orthogonal allpass dispersion,
  and *jiva* cotton-thread buzz.
- **Sympathetic *Taraf* Bank** (`TarafBank`): Up to `MAX_TARAF_STRINGS = 16`
  strings coupled passively via bridge admittance `|k| < 1.0`.
- **Tanpura** (`TanpuraSynth`): 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*,
  *Ni-Sa-Sa-Sa*) and 5-string continuous cyclic drone.
- **Sitar** (`SitarSynth`): Main *baj* string with continuous *meend* (`0..=700`
  cents), *chikari* drones, and 11–13 *taraf* sympathetic strings.
- **Sarod** (`SarodSynth`): Fretless *baj* waveguide with *java* plectrum
  transient, *chikari*, *taraf*, and warm *chamra* body resonance.
- **Rudra / Saraswati Veena** (`VeenaSynth`): *Gamaka*/*kampita* deflection
  modulation and hollow *tumbi* modal body (`<= MAX_MODES = 32`).
- **Santoor** (`SantoorSynth`): Multi-course hammered zither (`<= MAX_STRINGS = 32`)
  with dual-strike *mezrab* excitation and course detune shimmer.

## Example

```rust
use indian_plucked_drone::{SitarConfig, SitarSynth, TanpuraConfig, TanpuraSynth};

let mut tanpura = TanpuraSynth::new(48_000.0, TanpuraConfig::default()).unwrap();
let mut sitar = SitarSynth::new(48_000.0, SitarConfig::yaman_11(261.63)).unwrap();
sitar.pluck_baj(261.63, 0.85, 0.14).unwrap();
sitar.set_meend_cents(200.0).unwrap();

let mut buf = [0.0; 512];
tanpura.render_block(&mut buf).unwrap();
sitar.render_block(&mut buf).unwrap();
```

## Verification

```bash
cargo clippy --locked -p indian-plucked-drone --all-targets -- -D warnings
cargo test --locked -p indian-plucked-drone
```
