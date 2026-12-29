# web-audio-sink

`web-audio-sink` is the browser playback seam for the music stack.

It starts where the virtual audio pipeline ends:

```text
PCM samples -> Web Audio AudioBuffer -> browser speakers
```

The package does not parse notes or synthesize instruments. It accepts already
rendered mono signed 16-bit PCM samples, converts them to Web Audio's
floating-point format, and schedules them on an `AudioContext`.

## Usage

The sink has no default audio device. The application creates an
`AudioContext` and passes it in; the library never looks one up on
`globalThis` and never constructs one.

```typescript
import { playPcmBuffer } from "@coding-adventures/web-audio-sink";

const buffer = {
  samples: new Int16Array([0, 4096, 8192, 4096, 0, -4096]),
  format: { sampleRateHz: 44100, channelCount: 1, bitDepth: 16 as const },
};

// Most browsers require playback to start from a user gesture, so the
// application boundary is usually an event handler.
button.addEventListener("click", async () => {
  const audioContext = new AudioContext();
  await playPcmBuffer(buffer, { audioContext, gain: 0.2 });
});
```

`options.audioContext` is typed as `AudioContextLike`, the narrow interface
the sink actually calls:

| Member | Use |
|--------|-----|
| `currentTime` | default start time |
| `destination` | end of the audio graph |
| `createBuffer` | holds the converted samples |
| `createBufferSource` | plays the buffer |
| `createGain` | applies the volume |
| `state`, `resume()` | optional; wakes a suspended context |
| `close()` | optional; used with `closeContextWhenDone` |

A browser `AudioContext` satisfies it, and so does an in-memory fake in a test.

## Capabilities

Playback needs audio output. `required_capabilities.json` schema v1 has no
audio or device category, so its `capabilities` list is empty and the need is
recorded only in the justification text (a known gap, see issue 24092).
Static capability tooling cannot check it; the injected parameter and the
source check in `tests/host-boundary.test.ts` are what hold the boundary.

## API

| Export | Description |
|--------|-------------|
| `validatePcmBuffer` | Checks mono signed 16-bit PCM metadata and samples |
| `pcmSamplesToFloat32` | Converts integer PCM samples into Web Audio floats |
| `createAudioBufferFromPcm` | Copies PCM into an `AudioBuffer` |
| `playPcmBuffer` | Schedules a complete buffer and resolves on `ended` |

## Development

```bash
bash BUILD
```
