# coding-adventures-daw-mixer

Pure Python parity port of `DAW02` (`daw-mixer`): deterministic multichannel audio mixing, acyclic bus routing, sample-accurate parameter automation, and 4x True-Peak safety limiting.

## Features

- **Multichannel `AudioBlock`**: Planar channel-major `float` buffers bounded by `MAX_CHANNELS = 16`, `MAX_BLOCK_FRAMES = 65_536`, `MIN_SAMPLE_RATE_HZ = 1.0`, and `MAX_SAMPLE_RATE_HZ = 384_000.0`, with safe `f32` and `i16` PCM narrowing (**CWE-681**).
- **Channel Strips (`ChannelStrip`, `AuxSend`, `SoloMode`)**: Linear/dB gain, mute, exclusive/multi solo, polarity invert, `-3 dB` constant-power stereo/multichannel panning (`-1.0..=1.0`), and pre/post-fader aux sends.
- **Acyclic Bus Routing (`StudioMixer`, `Bus`)**: Up to `MAX_BUSES = 32`, `MAX_STRIPS = 128`, and `MAX_SENDS = 256` with iterative Kahn topological sort rejecting self-loops and routing cycles atomically (**CWE-674 / CWE-835**).
- **Sample-Accurate Automation (`AutomationLane`, `AutomationCurve`)**: Up to `MAX_AUTOMATION_POINTS = 65_536` monotonic finite breakpoints with `Step`, `Linear`, and `Exponential` segment interpolation.
- **Metering & True-Peak Limiting (`MeterDetector`, `SafetyLimiter`)**: Sample peak, overflow-safe RMS, 4x polyphase FIR True-Peak metering, and lookahead/instantaneous brickwall limiting with FTZ (`1.0e-30`) denormal flushing.
- **Zero-CVE Pure Computation**: Zero third-party runtime dependencies, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), explicit integer range checks (**CWE-190**), and `capabilities: []`.

## Usage

```python
from daw_mixer import (
    AudioBlock,
    AuxSend,
    ChannelStrip,
    SafetyLimiterConfig,
    SoloMode,
    StudioMixer,
    db_to_linear,
)

mixer = StudioMixer(2, 4, 48_000.0, 2)
strip = ChannelStrip(0)
strip.set_gain_db(-6.0)
strip.set_pan(-0.25)
strip.add_send(AuxSend.new(1, 0.5, True))
mixer.add_strip(strip)
mixer.set_strip_solo(0, True, SoloMode.EXCLUSIVE)
mixer.set_bus_limiter(
    0,
    SafetyLimiterConfig(
        ceiling_linear=db_to_linear(-1.0),
        lookahead_seconds=0.0,
        release_seconds=0.05,
    ),
)

blk = AudioBlock.from_channels(48_000.0, [[0.8] * 4, [0.8] * 4])
master = AudioBlock(2, 4, 48_000.0)
mixer.process([blk], master)
```
