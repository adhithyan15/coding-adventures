# @coding-adventures/music-machine-web

Browser-safe deterministic sheet music parser, multi-track synthesizer, and Web Audio playback.

## Features

- **Text Score Parser**: Beginner-friendly sheet music parser (MUS01/MUS03) with linear-time directive and token parsing.
- **Portable Score Parser & Formatter**: Canonical `music-machine-score/v2` multi-track format (MUS04).
- **Deterministic JSON**: Bounded-depth JSON parser and deterministic sorted-key JSON serializer.
- **Multi-Track Synthesizer**: Polyphonic note synthesis with additive overtones, ADSR loudness envelopes, and General MIDI mapping.
- **Percussion Kit & Hi-Hat Choking**: Physical acoustic drums with hi-hat choke dynamics (MUS07).
- **Web Audio Sink**: Playback through an `AudioContext` the caller injects, with gain routing.
- **WAV Generation**: Deterministic 16-bit mono RIFF/WAVE export.
- **VER15 Hardened**: Comprehensive proof against CWE-20, CWE-190, CWE-400, CWE-674, CWE-1321, and CWE-1333.

## Playback takes an injected AudioContext

There is no default audio device. The application creates the context and passes
it in; tests pass a fake.

```ts
import { parseScore, playScore } from "@coding-adventures/music-machine-web";

await playScore(parseScore("C4/q"), { audioContext: new AudioContext() });
```
