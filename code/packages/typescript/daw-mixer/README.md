# @coding-adventures/daw-mixer

Pure, deterministic, zero-dependency studio mixing primitives for the DAW audio engine (`DAW02`):

- **Multichannel `AudioBlock`**: Planar channel-major `Float64Array[]` audio buffers bounded by `MAX_CHANNELS = 16`, `MAX_BLOCK_FRAMES = 65_536`, `MIN_SAMPLE_RATE_HZ = 1.0`, and `MAX_SAMPLE_RATE_HZ = 384_000.0`, with checked sizing, anti-aliasing guards, and safe `Float32Array` / `Int16Array` PCM narrowing (**CWE-681**).
- **Channel Strips (`ChannelStrip`, `AuxSend`, `SoloMode`)**: Linear/dB gain, mute, exclusive/multi solo, polarity invert, `-3 dB` constant-power stereo/multichannel panning (`-1.0..=1.0`), and pre/post-fader aux sends.
- **Acyclic Bus Routing (`StudioMixer`, `Bus`)**: Up to `MAX_BUSES = 32`, `MAX_STRIPS = 128`, and `MAX_SENDS = 256` with iterative Kahn topological sort rejecting self-loops and routing cycles atomically (**CWE-674 / CWE-835**).
- **Sample-Accurate Automation (`AutomationLane`, `AutomationCurve`)**: Up to `MAX_AUTOMATION_POINTS = 65_536` monotonic finite breakpoints with `Step`, `Linear`, and `Exponential` segment interpolation.
- **Metering & True-Peak Limiting (`MeterDetector`, `SafetyLimiter`)**: Sample peak, overflow-safe RMS, 4x polyphase FIR True-Peak metering, and lookahead/instantaneous brickwall limiting with FTZ denormal flushing.

## Example

```ts
import {
  AudioBlock,
  AuxSend,
  ChannelStrip,
  SoloMode,
  StudioMixer,
  dbToLinear,
} from "@coding-adventures/daw-mixer";

const mixer = new StudioMixer(2, 4, 48_000.0, 2);
const strip = new ChannelStrip(0);
strip.setGainDb(-6.0);
strip.setPan(-0.25);
strip.addSend(new AuxSend(1, 0.5, true));
mixer.addStrip(strip);
mixer.setStripSolo(0, true, SoloMode.Exclusive);
mixer.setBusLimiter(0, {
  ceilingLinear: dbToLinear(-1.0),
  lookaheadSeconds: 0.0,
  releaseSeconds: 0.05,
});

const input = AudioBlock.fromChannels(48_000.0, [
  new Float64Array([0.8, 0.8, 0.8, 0.8]),
  new Float64Array([0.8, 0.8, 0.8, 0.8]),
]);
const master = new AudioBlock(2, 4, 48_000.0);
mixer.process([input], master);
```

## Verification

```bash
npm run build
npm test
node ../ca-capability-analyzer/bin/cli.mjs --strict --dir .
```
