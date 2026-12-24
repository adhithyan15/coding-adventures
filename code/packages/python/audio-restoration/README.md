# coding-adventures-audio-restoration

Pure Python parity port of `AUD03` (`audio-restoration`): deterministic, zero-capability audio restoration suite with shared `WorkBudget` and atomic rollback.

## Features

- **Spectral Noise Reduction (`SpectralDenoiser`)**: STFT noise profile capture (mean + strided median blend), Ephraim-Malah decision-directed Wiener + oversubtraction gain, triangular frequency smoothing (`<= 15` bins), and `COLA_NORM_FLOOR = 1.0e-3` OLA synthesis.
- **De-Click / De-Crackle (`DeClicker`, `DeCrackle`)**: `O(N)` `collections.deque` sliding-window median/MAD detector with bounded cubic Hermite or regularized Levinson-Durbin AR interpolation (`<= MAX_CLICK_RUN = 128`).
- **De-Clip (`DeClipper`)**: Hard-clip dome reconstruction via slope-constrained cubic Hermite or regularized Least-Squares (`method="ls"`) solver (`<= MAX_CLIP_RUN = 128`).
- **Harmonic & Adaptive De-Hummer (`DeHummer`)**: Pole-checked 2nd-order DFII-T RBJ notch cascade (`50/60 Hz` + `1..=10` harmonics, `|p| < 1.0`) with optional Goertzel adaptive frequency tracking.
- **Split-Band De-Esser (`DeEsser`)**: Pole-checked LR4 allpass crossover + RBJ bandpass detector + smooth RMS gain reduction.
- **Phase & DC-Offset Repair (`DcRemover`, `remove_dc_mean`, `PhaseRepair`)**: Passive 1-pole DC blocker (`R in [0.95, 0.9999]`), Neumaier-compensated mean removal, and stereo polarity/delay phase alignment.
- **Composable Pipeline (`RestorationChain`)**: Multi-channel (`1..=16`) up to `MAX_CHAIN_STAGES = 16` stages with shared `WorkBudget` and atomic rollback.

## Usage

```python
from audio_restoration import DcRemoverConfig, DeHummerConfig, RestorationChain

chain = RestorationChain(48_000.0, 2)
chain.add_dc_remover(DcRemoverConfig())
chain.add_de_hummer(DeHummerConfig())
out = chain.process([[0.25] * 1024, [-0.25] * 1024])
```
