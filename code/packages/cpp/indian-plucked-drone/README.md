# cpp/indian-plucked-drone

Header-only pure ISO C++17 (zero `<cmath>`, zero `-lm`, zero external dependencies) physical/waveguide models for Indian classical plucked and drone instruments (`IND02`) in namespace `ca::indian_plucked_drone`, maintaining parity with `rust/indian-plucked-drone`:

- **Passive *Jawari* Curved Bridge** (`JawariBridge`): Asymmetric grazing reflection (`|R_jawari| <= 1.0`), DC-preserving orthogonal lattice allpass dispersion, and *jiva* cotton-thread buzz.
- **Continuous Fractional-Delay Waveguide** (`PluckedString`): Smooth click-free *meend* string-pull pitch bends (`0..=700` cents) and fretless slides.
- **Sympathetic *Taraf* Bank** (`TarafBank`): Up to `MAX_TARAF_STRINGS = 16` strings coupled passively via bridge admittance `|k| < 1.0`.
- **Tanpura** (`TanpuraSynth`): 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*, *Ni-Sa-Sa-Sa*), 5-string, and custom drone cycles with *jawari* + *jiva* shimmer and *tumbi* gourd resonance.
- **Sitar** (`SitarSynth`): Main *baj* string with continuous *meend* (`0..=700` cents), *chikari* drones, and 11–13 *taraf* sympathetic strings.
- **Sarod** (`SarodSynth`): Fretless *baj* waveguide with *java* plectrum transient, *chikari*, *taraf*, and warm *chamra* body resonance.
- **Rudra / Saraswati Veena** (`VeenaSynth`): *Gamaka*/*kampita* deflection modulation and hollow *tumbi* modal body (`<= MAX_MODES = 32`).
- **Santoor** (`SantoorSynth`): Multi-course hammered zither (`<= MAX_STRINGS = 32`) with dual-strike *mezrab* excitation and course detune shimmer.

## Example

```cpp
#include "indian_plucked_drone.hpp"
#include <vector>

int main() {
    namespace ipd = ca::indian_plucked_drone;
    ipd::TanpuraSynth tanpura(48000.0, ipd::TanpuraConfig{});
    ipd::SitarSynth sitar(48000.0, ipd::SitarConfig::yaman_11(261.63));
    sitar.pluck_baj(261.63, 0.85, 0.14);
    sitar.set_meend_cents(200.0);

    std::vector<double> buf(512, 0.0);
    tanpura.render_block(buf);
    sitar.render_block(buf);
    return 0;
}
```

## Verification

```sh
sh tools/run.sh
```
