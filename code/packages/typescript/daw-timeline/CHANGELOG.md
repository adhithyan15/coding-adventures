# Changelog

## 0.1.0

- Initial TypeScript port of `DAW04` (`@coding-adventures/daw-timeline`).
- Implemented `TimelineError` subclass hierarchy (`InvalidParameterError`, `ArithmeticOverflowError`, `LimitExceededError`, `OverlapError`, `NotFoundError`, `BufferTooSmallError`) with `safeFormatValue`, `BigInt` `u64`/`i64` checked arithmetic, and raw-bounds-before-FTZ float validation.
- Implemented immutable `ClipSource` pool (`MidiClip`, `AudioClip` with `Float64Array` defensive copies, `AutomationClip` with `Float64Array` breakpoint storage), `NoteEvent` MPE & overlap validation, `ClipInstance` mapping, and `splitClipBounds`.
- Implemented deterministic quantize/swing engine (`1/1`..`1/64`, `Straight`/`Triplet`/`Dotted`, `quantizeTickSwungChecked`, `quantizeTick`, `quantizeMidiClip`).
- Implemented `Transport`, `TimeSignature`, `TempoMap` (`Constant`/`LinearRamp`), Indian `TalaGrid` (`Teental`, `Jhaptaal`, `Rupak`, `Adi`, `Ektaal`, `Dadra`, `Keherwa`, and `Custom`), `ticksToSampleCount`, `tickToBarBeatTick`, and `talaPositionAtTick`.
- Implemented `Timeline` with `Map`-based CWE-1321-safe lookups, non-destructive `splitClip`/`trimClip`/`slipClip`/`setClipLoop`, and sample-accurate transactional `scheduleBlock`/`advanceBlock` using an exhausted `clipNextTick` sentinel.
- Added byte-identical `daw-timeline.warrant`, `required_capabilities.json` (`capabilities: []`), unit tests, VER15 hostile-input tests, and `SplitMix64` property-based/fuzz tests via `@coding-adventures/test-bootstrap`.
