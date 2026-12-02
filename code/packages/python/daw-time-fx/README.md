# coding-adventures-daw-time-fx

Pure Python deterministic studio time and modulation DSP effects for digital audio workstations (DAW06).

Zero third-party runtime dependencies, zero `re`, zero `eval`/`exec`/`pickle`/`ctypes`, and pure capabilities (`[]`).

## Processors

1. **`TapeDelay` (`DelayMode.STEREO`, `DelayMode.PING_PONG`)**: Modulated stereo and ping-pong tape delay with 4-point cubic Hermite fractional delay interpolation up to `10.0 s`, bounded feedback (`|g| <= 0.995`), LFO wow/flutter, 1-pole tape damping lowpass, soft `tanh` tape saturation, and FTZ denormal flushing.
2. **`Chorus`**: Multi-voice (`1..=8`) modulated cubic-Hermite delay lines per channel with phase spread, bounded feedback, overflow-safe voice averaging, and dry/wet mix.
3. **`ThroughZeroFlanger`**: Dual delay lines per channel (reference + modulated) crossing smoothly through zero relative delay with configurable polarity inversion (`invert`) and bounded feedback.
4. **`Phaser`**: Up to `16` cascaded 1st-order bilinear all-pass stages swept exponentially strictly below Nyquist (`< 0.495 * sample_rate_hz`) with bounded feedback (`|g| <= 0.995`).
5. **`FdnReverb` (`FdnMatrix.HADAMARD`, `FdnMatrix.HOUSEHOLDER`)**: 8-channel unitary Feedback Delay Network reverb with mutually prime delay lengths scaled by sample rate and room size, RT60 decay gains, 1-pole HF damping, optional pre-delay, and proved Lyapunov energy decay.

## Usage

```python
from daw_time_fx import DelayMode, TapeDelay, TapeDelayConfig

delay = TapeDelay(
    48_000.0,
    2,
    TapeDelayConfig(mode=DelayMode.PING_PONG, delay_seconds=0.25, feedback=0.5, mix=0.4),
)
left = [1.0] + [0.0] * 127
right = [0.0] * 128
delay.process_block([left, right])
```

## Security & Robustness Invariants

- **CWE-20**: All configuration scalars and input samples reject `NaN`, `±Inf`, booleans (`bool`), and out-of-range values fail-closed. Subnormals (`|x| < 1.0e-30`) and `-0.0` flush to `+0.0`.
- **CWE-190 / CWE-369**: Checked integer sizing, `OverflowError` guards on huge ints, and explicit `ZeroDivision` / `ZeroDimension` errors.
- **CWE-400**: Upfront static bounds (`MAX_CHANNELS=16`, `MAX_BLOCK_FRAMES=65_536`, `MAX_DELAY_SECONDS=10.0`, `MAX_VOICES=8`, `MAX_STAGES=16`).
- **CWE-674**: Strictly iterative execution (zero recursion).
- **CWE-681**: Overflow-safe scaling in cubic Hermite interpolation, convex mixing, voice averaging, and 8x8 unitary transforms.
- **Transactional Error Atomicity**: Any error during `process_block` leaves both caller buffers and processor state unchanged.
