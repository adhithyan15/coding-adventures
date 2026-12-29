# @coding-adventures/daw-studio-web

Browser-ready `Float64Array` multi-track DAW studio session engine, zero-regex iterative JSON project serializer/parser, offline WAV bounce, and `AudioWorklet` / Web Audio sink host adapter (`DAW07`).

## Features

- **18-Instrument Rack**:
  - Western synthesizers: `Subtractive` (`synth-subtractive`), `FmWavetable` (`synth-fm-wavetable`), `PhysicalGranular` (`synth-physical-granular`).
  - Indian plucked & drone: `Tanpura`, `Sitar`, `Sarod`, `Veena`, `Santoor` (`indian-plucked-drone`).
  - Indian wind, reed & bowed: `Bansuri`, `Shehnai`, `Harmonium`, `Sarangi` (`indian-wind-bowed-reed`).
  - Indian percussion with *Bol* notation: `Tabla`, `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, `Dholak` (`indian-percussion`).
- **Timeline, Transport & Microtonality**: Integrates `daw-timeline`, `midi-core`, and `indian-music-theory` (22-Shruti & MPE pitch bend).
- **Per-Track FX & Master Limiting**: 3-band `ParametricEq` and `Compressor` (`daw-eq-dynamics`), `TapeDelay` and `FdnReverb` (`daw-time-fx`), `OnePoleSmoother` (`daw-envelope-lfo`), and `ChannelStrip` + `SafetyLimiter` (`daw-mixer`).
- **Browser & Offline Hosts**:
  - `renderBlock(left, right)` with internal `<= 4096`-frame sub-blocking, `[-1, 1]` bounding, and FTZ (`1e-30`) canonicalization.
  - `bounceWavBytes(durationSeconds)` producing mono 16-bit RIFF/WAVE bytes via `pcm-audio`.
  - `StudioAudioWorkletHost` & `renderToWebAudioSink` composing `web-audio-sink`.
- **Zero-CVE Security**: Zero external npm dependencies, zero `node:` imports in `src/`, zero regular expressions (`CWE-1333`), zero recursion in JSON parsing (`CWE-674`), `Map`-only ID lookup tables (`CWE-1321`), and strict capacity/depth/byte-size bounds (`CWE-400`).

## Usage

```ts
import {
  InstrumentKind,
  StudioProject,
  StudioSession,
  defaultTrackFxConfig,
} from "@coding-adventures/daw-studio-web";

const project = new StudioProject({
  sampleRateHz: 44100,
  tempoBpm: 120,
  ppqn: 480,
  tracks: [
    {
      id: "lead",
      name: "Lead Synth",
      instrument: InstrumentKind.Subtractive,
      midiChannel: 0,
      gainDb: -3.0,
      pan: 0.0,
      mute: false,
      solo: false,
      fx: defaultTrackFxConfig(),
      clips: [
        {
          id: "clip-1",
          startTick: 0,
          durationTicks: 960,
          notes: [
            { startTick: 0, durationTicks: 480, note: 60, velocity: 100, pitchBendCents: 0 },
          ],
        },
      ],
    },
  ],
});

const session = StudioSession.fromProject(project);
session.play();
const left = new Float64Array(1024);
const right = new Float64Array(1024);
session.renderBlock(left, right);
const wavBytes = session.bounceWavBytes(1.0);
```

## Playback takes an injected AudioContext

There is no default audio device. The application creates the context and
passes it to `renderToWebAudioSink`; tests pass an in-memory fake.

```ts
import { renderToWebAudioSink } from "@coding-adventures/daw-studio-web";

// `session` is the StudioSession built above; `button` is in your page.
button.addEventListener("click", async () => {
  await renderToWebAudioSink(session, 1.0, { audioContext: new AudioContext() });
});
```

`required_capabilities.json` schema v1 has no audio or device category, so this
audio-output need is recorded only in the manifest's justification text.
