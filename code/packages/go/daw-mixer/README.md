# daw-mixer

`dawmixer` is a standalone, zero-dependency Go 1.26 implementation of the
DAW02 studio mixing engine, maintaining behavioral parity with
`code/packages/rust/daw-mixer` and the normative contract in
[DAW02-studio-mixer-and-buses.md](../../../specs/DAW02-studio-mixer-and-buses.md)
and [daw-mixer.warrant](./daw-mixer.warrant).

## Features

- **Multichannel `AudioBlock`**: Channel-major `float64` audio buffers bounded
  by `MaxChannels = 16`, `MaxBlockFrames = 65536`, `MinSampleRateHz = 1.0`, and
  `MaxSampleRateHz = 384000.0`, with atomic `float32` / `int16` PCM narrowing.
- **Channel Strips (`ChannelStrip`, `AuxSend`, `SoloMode`)**: Linear/dB gain,
  mute, exclusive/multi solo, polarity invert, `-3 dB` constant-power panning,
  and pre/post-fader aux sends.
- **Acyclic Bus Routing (`StudioMixer` / `MixerEngine`, `Bus`)**: Up to
  `MaxBuses = 32`, `MaxStrips = 128`, and `MaxSends = 256` with iterative Kahn
  topological sort rejecting self-loops and routing cycles atomically.
- **Sample-Accurate Automation (`AutomationLane`)**: Up to
  `MaxAutomationPoints = 65536` monotonic finite breakpoints with `CurveStep`,
  `CurveLinear`, and `CurveExponential` segment interpolation.
- **Metering & True-Peak Safety Limiting (`MeterDetector`, `SafetyLimiter`)**:
  Sample peak, overflow-safe RMS, 4x oversampled polyphase FIR true-peak
  metering, and lookahead/instantaneous brickwall ceiling limiting with FTZ
  (`1e-30`, `-0.0 -> +0.0`) canonicalization.
- **Warrant Primitives**: Exported integer/natural validation, clamping, and
  bus-edge checks matching every operation in `daw-mixer.warrant`.

## Verification

```bash
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
