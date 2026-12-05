# coding-adventures-indian-plucked-drone

Pure Python parity port of `IND02` (`indian-plucked-drone`): deterministic physical and waveguide models for Indian classical plucked and drone instruments without external dependencies.

## Features

- **Passive *Jawari* Curved Bridge & *Jiva* Thread (`JawariBridge`)**: Asymmetric grazing bridge reflection (`|R_jawari| <= 1.0`), DC-preserving orthogonal symmetric lattice allpass formant dispersion (`|a| <= 0.85`), and bounded *jiva* cotton-thread grazing micro-impulses.
- **Sympathetic *Taraf* String Bank (`TarafBank`)**: Up to `MAX_TARAF_STRINGS = 16` high-Q waveguides coupled passively to the main bridge via admittance `|k| < 1.0`.
- **Tanpura (`TanpuraSynth`)**: 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*, *Ni-Sa-Sa-Sa*), 5-string, and custom drone cycles with sample-accurate pluck scheduling, *jawari* + *jiva* shimmer, and *tumbi* gourd resonance.
- **Sitar (`SitarSynth`)**: Main *baj* string with continuous *meend* pitch bends (`0..=700` cents) without fret-step artifacts, *chikari* drone strings, 11-13 (up to `16`) *taraf* sympathetic strings, and *tumba* modal body.
- **Sarod, Rudra/Saraswati Veena & Santoor (`SarodSynth`, `VeenaSynth`, `SantoorSynth`)**: Fretless *meend* glides (`[-700, +700]` cents) + *java* transient, *gamaka*/*kampita* deflection modulation + *tumbi* resonator, and multi-course hammered *santoor* with dual-strike *mezrab* excitation (`<= MAX_STRINGS = 32`).
- **Zero-CVE Pure Computation**: Pure Python stdlib only, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), FTZ denormal flushing (`SUBNORMAL_THRESHOLD = 1.0e-30`), transactional `render_block`, and `capabilities: []`.

## Usage

```python
from indian_plucked_drone import (
    SantoorConfig,
    SantoorSynth,
    SitarConfig,
    SitarSynth,
    TanpuraConfig,
    TanpuraSynth,
)

tanpura = TanpuraSynth(48_000.0, TanpuraConfig.default())
block = [0.0] * 512
tanpura.render_block(block)

sitar = SitarSynth(48_000.0, SitarConfig.yaman_11(261.63))
sitar.pluck_baj(261.63, 0.9, 0.14)
sitar.set_meend_cents(200.0)
sitar.render_block(block)

santoor = SantoorSynth(48_000.0, SantoorConfig.standard_10_courses(261.63))
santoor.strike_course(0, 0.85)
santoor.render_block(block)
```
