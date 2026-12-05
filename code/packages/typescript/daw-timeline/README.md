# @coding-adventures/daw-timeline

Pure, deterministic, zero-dependency DAW arrangement timeline, piano-roll MIDI/MPE sequencer, quantize/swing engine, bar/beat/Indian-*Tala* transport with piecewise-constant and linear-ramp tempo map, and sample-accurate block scheduler (`DAW04`).

## Features

- **Non-Destructive Arrangement & Piano-Roll**: `Timeline` (`MAX_TRACKS = 128`, `MAX_CLIPS = 8192`) with `Audio`, `Midi`, `Instrument`, and `Automation` tracks, mute/solo-in-place, `NonOverlapping`/`Layered` policies, immutable `ClipSource` pool (`MidiClip`, `AudioClip` with defensively copied `Float64Array`, `AutomationClip` with `Float64Array` values), and non-destructive `splitClip`, `trimClip`, `slipClip`, and `setClipLoop`.
- **Quantize & Swing Engine**: `1/1`..`1/64` (`Straight`, `Triplet`, `Dotted`) grid quantization with `strength in [0.0, 1.0]` and MPC-style `swing in [0.0, 0.75]` using exact `BigInt` arithmetic (`quantizeTickSwungChecked`, `quantizeMidiClip`).
- **Bar / Beat / *Tala* Transport & Tempo Map**: `Stopped`/`Playing`/`Paused`/`Recording` transport, cycle loop region, validated time signatures (`denominator in {1, 2, 4, 8, 16, 32}`), classical Indian *Tala* presets (`Teental`, `Jhaptaal`, `Rupak`, `Adi`, `Ektaal`, `Dadra`, `Keherwa`) & `Custom` vibhags, and piecewise-constant / linear-ramp `TempoMap` (`MAX_TEMPO_POINTS = 65_536`).
- **Sample-Accurate Block Scheduler**: `scheduleBlock` / `advanceBlock` emit `[0, blockFrames)` events (`NoteOn`, `NoteOff`, `AutomationValue`, `AudioSlice`, `LoopWrap`, `TalaMarker`) with `clipNextTick` exhaustion tracking and strict transactional atomicity.
- **VER15 Zero-CVE Hardening**: Zero runtime dependencies, zero Node APIs in `src/`, zero regexes (CWE-1333), zero recursion (CWE-674), `Map`-only lookups (CWE-1321), raw bounds checked before FTZ (`1.0e-30`) flushing, and `BigInt` checked `u64` arithmetic (CWE-190/CWE-369).

## Usage

```ts
import {
  Timeline,
  MidiClip,
  NoteEvent,
  midiSource,
  TrackKind,
  PlacementPolicy,
  TransportState,
} from "@coding-adventures/daw-timeline";

const tl = new Timeline(480, 48_000.0, 120.0);
const trackId = tl.addTrack("Lead", TrackKind.Midi, PlacementPolicy.NonOverlapping);
const note = new NoteEvent(0n, 240n, 0, 60, 100, 0.0, 0.5, 0.25);
const srcId = tl.registerSource(midiSource(new MidiClip(480n, [note])));
tl.placeClip(trackId, srcId, 0n, 480n, 0n, 1.0);
tl.transport.setState(TransportState.Playing);

const events = tl.scheduleBlock(24_000);
```
