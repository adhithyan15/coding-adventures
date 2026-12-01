# @coding-adventures/indian-music-theory

Self-contained, zero-dependency, Zero-CVE TypeScript implementation of `IND01`: Indian classical music theory, 22-Shruti exact-rational tuning, bounded Scala (`.scl`) parsing, Hindustani *Thaats* & Carnatic 72-*Melakartas*, canonical *Ragas*, *Talas* & *Tihai* solving, microtonal ornament curves, and MIDI 1.0 / MPE `Uint8Array` export.

## Features

- **22-Shruti Just Intonation (`shruti`)**: Canonical Bharata/Daniélou/Chandraguptan ratios (`1/1` through `243/128`) with exact `bigint` `u64`/`u128` rational arithmetic (`gcdU64`, `RationalRatio.checkedMul`, `checkedDiv`, `normalizeToOctave`) and `Sa` tonic transposition in `[20.0, 2000.0]` Hz.
- **Bounded Scala `.scl` Parser (`scl`)**: Iterative, zero-regex (`CWE-1333`), bounded (`MAX_SCL_BYTES = 65536`, `MAX_SCL_DEGREES = 128`) parser & 22-Shruti exporter.
- **Thaats, Melakartas & Ragas (`raga`)**: All 10 Hindustani *Thaats*, algorithmic & validated 72 Carnatic *Melakartas*, and 17 canonical *Ragas* (*Yaman*, *Bhairav*, *Bhairavi*, *Bhimpalasi*, *Darbari Kanada*, *Malkauns*, *Bageshri*, *Khamaj*, *Todi*, *Kalyani*, *Shankarabharanam*, *Kharaharapriya*, *Mayamalavagowla*, *Mohanam*, *Hamsadhwani*, *Desh*, *Bhoopali*).
- **Talas & Tihai Solver (`tala`)**: 12 canonical *Talas* with *Vibhag*/*Anga*, *Sam*/*Tali*/*Khali*, *Laya*/*Layakari*, and deterministic *Sam*-landing `tihaiSolve`.
- **Ornaments & MPE Export (`ornament`, `mpe`)**: Continuous *Meend*, *Gamaka*, *Andolan*, and *Kan-Swar* curves exported to bounded MIDI 1.0 / MPE `Uint8Array` byte streams (`±48` semitones, 14-bit Pitch Bend, `CC74`, Channel Pressure).

## Example

```ts
import {
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  MeendKind,
  configureLowerZone,
  encodeMidiMessages,
  exportOrnamentNote,
  generateMeendCurve,
  melakartaInfo,
  shrutiRatio,
  tihaiSolve,
} from "@coding-adventures/indian-music-theory";

const antaraGa = shrutiRatio(7); // 5/4
const kalyani = melakartaInfo(65); // Mechakalyani
const tihai = tihaiSolve(16, 5, 1); // startBeat = 15

const curve = generateMeendCurve(0.0, 203.91, 0.25, 8, MeendKind.SmoothCosine);
const events = [
  ...configureLowerZone(4, DEFAULT_MPE_BEND_RANGE_SEMITONES),
  ...exportOrnamentNote(1, 60, 100, curve, DEFAULT_MPE_BEND_RANGE_SEMITONES),
];
const midiBytes = encodeMidiMessages(events); // Uint8Array
```
