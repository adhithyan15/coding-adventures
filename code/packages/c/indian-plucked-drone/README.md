# c/indian-plucked-drone

Pure ISO C17 (zero `<math.h>`, zero `-lm`, zero external dependencies) physical/waveguide models for Indian classical plucked and drone instruments (`IND02`), maintaining bit-accurate parity with `rust/indian-plucked-drone`:

- **Passive *Jawari* Curved Bridge** (`ipd_jawari_t`): Asymmetric grazing reflection (`|R_jawari| <= 1.0`), DC-preserving orthogonal lattice allpass dispersion, and *jiva* cotton-thread buzz.
- **Continuous Fractional-Delay Waveguide** (`ipd_plucked_string_t`): Smooth click-free *meend* string-pull pitch bends (`0..=700` cents) and fretless slides without fret-step artifacts.
- **Sympathetic *Taraf* Bank** (`ipd_taraf_bank_t`): Up to `IPD_MAX_TARAF_STRINGS = 16` strings coupled passively via bridge admittance `|k| < 1.0`.
- **Tanpura** (`ipd_tanpura_t`): 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*, *Ni-Sa-Sa-Sa*), 5-string, and custom drone cycles with *jawari* + *jiva* shimmer and *tumbi* gourd resonance.
- **Sitar** (`ipd_sitar_t`): Main *baj* string with continuous *meend* (`0..=700` cents), *chikari* drones, and 11–13 *taraf* sympathetic strings.
- **Sarod** (`ipd_sarod_t`): Fretless *baj* waveguide with *java* plectrum transient, *chikari*, *taraf*, and warm *chamra* body resonance.
- **Rudra / Saraswati Veena** (`ipd_veena_t`): *Gamaka*/*kampita* deflection modulation and hollow *tumbi* modal body (`<= IPD_MAX_MODES = 32`).
- **Santoor** (`ipd_santoor_t`): Multi-course hammered zither (`<= IPD_MAX_STRINGS = 32`) with dual-strike *mezrab* excitation and course detune shimmer.

## Example

```c
#include "indian_plucked_drone.h"

int main(void) {
    ipd_tanpura_t *tanpura = NULL;
    ipd_sitar_t *sitar = NULL;
    double buf[512];

    ipd_tanpura_config_t tcfg = ipd_tanpura_default_config(130.81, IPD_TANPURA_PA_SA_SA_SA);
    if (ipd_tanpura_create(48000.0, &tcfg, &tanpura) != IPD_OK) return 1;
    if (ipd_sitar_create_yaman_11(48000.0, 261.63, &sitar) != IPD_OK) {
        ipd_tanpura_destroy(&tanpura);
        return 1;
    }

    ipd_sitar_pluck_baj(sitar, 261.63, 0.85, 0.14);
    ipd_sitar_set_meend_cents(sitar, 200.0);
    ipd_tanpura_render_block(tanpura, buf, 512);
    ipd_sitar_render_block(sitar, buf, 512);

    ipd_sitar_destroy(&sitar);
    ipd_tanpura_destroy(&tanpura);
    return 0;
}
```

## Verification

```sh
sh tools/run.sh
```
