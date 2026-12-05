# coding-adventures-synth-physical-granular

Pure Python parity port of `SYN03` (`synth-physical-granular`): deterministic physical modeling and granular cloud DSP synthesizers with zero third-party runtime dependencies.

## Features

- **Extended Karplus-Strong Plucked String (`KarplusStrongString`, `KarplusStrongConfig`)**:
  - 1st-order Thiran allpass (`FractionalDelayMode.THIRAN_ALLPASS`) with proved sample-by-sample Lyapunov energy passivity (`total_energy_sq()`), or 4-point centered cubic Lagrange (`FractionalDelayMode.LAGRANGE_CUBIC`) for continuous *meend* glides.
  - Bridge 1-pole lowpass damping (`|g| < 1.0`), pick-position comb filter (`0.0..=1.0`), and pitch-bend / per-sample frequency curves (`set_frequency`, `set_pitch_bend_semitones`, `process_block_with_freq`).
- **Bidirectional Digital Waveguide (`BidirectionalWaveguide`, `BidirectionalWaveguideConfig`)**:
  - Coupled right-going and left-going traveling waves with nut (`|r_nut| <= 1.0`) and bridge (`|g_bridge| < 1.0`) reflections, pick-position excitation, pickup position (`0.0..=1.0`), and passive Lyapunov decay.
- **Modal Body Resonator Bank (`ModalResonator`, `ModalMode`)**:
  - Up to `MAX_MODES = 64` damped conjugate-pole resonators (`|p_i| < 1.0`, Nyquist guard `freq_hz < 0.495 * sr`) with strict per-sample energy decay and FTZ (`1.0e-30`).
- **Granular Cloud Synthesizer (`GranularSynth`, `GranularConfig`, `GrainWindow`, `GrainInterpolation`)**:
  - Bounded grain pool (`MAX_GRAINS = 128`) and mono source buffer (`MAX_SOURCE_SAMPLES = 16_777_216`), Hann/Tukey/Gaussian windows, Linear/CubicHermite interpolation, deterministic `SplitMix64` jitter, and overlap-normalized equal-power stereo output.
- **Zero-CVE Pure Computation**: Pure Python stdlib only, zero regexes, zero recursion, strict `bool`/huge-int/bounds-before-FTZ/list-aliasing guards, transactional error atomicity, and `capabilities: []`.

## Usage

```python
from synth_physical_granular import (
    GrainWindow,
    GranularConfig,
    GranularSynth,
    KarplusStrongConfig,
    KarplusStrongString,
    ModalMode,
    ModalResonator,
)

ks = KarplusStrongString(48_000.0, KarplusStrongConfig(frequency_hz=220.0))
ks.pluck(1.0, 42)
string_out = [0.0] * 256
ks.process_block(None, string_out)

modal = ModalResonator(48_000.0, [ModalMode(freq_hz=220.0, decay_seconds=0.8, amplitude=0.5)])
body_out = [0.0] * 256
modal.process_block(string_out, body_out)

cloud = GranularSynth(48_000.0, body_out, GranularConfig(window=GrainWindow.Hann()))
left = [0.0] * 256
right = [0.0] * 256
cloud.render_block(left, right)
```
