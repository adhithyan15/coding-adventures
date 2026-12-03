# daw-mixer

Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency studio mixing
primitives for the DAW audio engine (`DAW02`):

- **Multichannel `AudioBlock`** (`AudioBlock`): Planar channel-major `f64`
  audio buffers bounded by `MAX_CHANNELS = 16`, `MAX_BLOCK_FRAMES = 65_536`,
  `MIN_SAMPLE_RATE_HZ = 1.0`, and `MAX_SAMPLE_RATE_HZ = 384_000.0`, with safe
  `f32` and `i16` PCM narrowing (`CWE-681`).
- **Channel Strips** (`ChannelStrip`, `AuxSend`, `SoloMode`): Linear/dB gain,
  mute, exclusive/multi solo, polarity invert, `-3 dB` constant-power
  stereo/multichannel panning (`-1.0..=1.0`), and pre/post-fader aux sends.
- **Acyclic Bus Routing** (`StudioMixer`, `Bus`): Up to `MAX_BUSES = 32`,
  `MAX_STRIPS = 128`, and `MAX_SENDS = 256` with iterative Kahn topological
  sort rejecting self-loops and routing cycles atomically (`CWE-674 / CWE-835`).
- **Sample-Accurate Automation** (`AutomationLane`, `AutomationCurve`): Up to
  `MAX_AUTOMATION_POINTS = 65_536` monotonic finite breakpoints with `Step`,
  `Linear`, and `Exponential` segment interpolation.
- **Metering & True-Peak Limiting** (`MeterDetector`, `SafetyLimiter`):
  Sample peak, overflow-safe RMS, 4x polyphase FIR True-Peak metering, and
  lookahead/instantaneous brickwall limiting with FTZ denormal flushing.

## Example

```rust
use daw_mixer::{
    db_to_linear, AudioBlock, AuxSend, ChannelStrip, SafetyLimiterConfig, SoloMode, StudioMixer,
};

let mut mixer = StudioMixer::new(2, 4, 48_000.0, 2).unwrap();
let mut strip = ChannelStrip::new(0).unwrap();
strip.set_gain_db(-6.0).unwrap();
strip.set_pan(-0.25).unwrap();
strip.add_send(AuxSend::new(1, 0.5, true).unwrap()).unwrap();
mixer.add_strip(strip).unwrap();
mixer.set_strip_solo(0, true, SoloMode::Exclusive).unwrap();
mixer
    .set_bus_limiter(
        0,
        Some(SafetyLimiterConfig {
            ceiling_linear: db_to_linear(-1.0).unwrap(),
            lookahead_seconds: 0.0,
            release_seconds: 0.05,
        }),
    )
    .unwrap();

let input = AudioBlock::from_channels(48_000.0, &[&[0.8; 4], &[0.8; 4]]).unwrap();
let mut master = AudioBlock::new(2, 4, 48_000.0).unwrap();
mixer.process(&[input], &mut master).unwrap();
assert!(master.samples().iter().all(|s| s.is_finite()));
```

## Verification

```bash
cargo clippy --locked -p daw-mixer --all-targets -- -D warnings
cargo test --locked -p daw-mixer
```
