# coding-adventures-daw-timeline

Pure Python, deterministic, zero-dependency implementation of **DAW04**: non-destructive arrangement timeline, piano-roll MIDI/MPE clip model, deterministic quantize/swing engine, Bar/Beat/Indian-*Tala* transport with piecewise-constant and linear-ramp tempo map, and sample-accurate block scheduler.

## Features

- **Non-Destructive Arrangement & Piano-Roll (`clip`, `timeline`)**:
  - `Timeline` (`MAX_TRACKS = 128`, `MAX_CLIPS = 8192`) with `Audio`, `Midi`, `Instrument`, and `Automation` tracks, mute/solo-in-place audibility, and `NonOverlapping` / `Layered` placement policies.
  - Non-destructive `split_clip`, `trim_clip`, `slip_clip`, and `set_clip_loop` operations operating strictly on `ClipInstance` metadata without mutating `ClipSource` buffers.
  - Piano-roll `NoteEvent` with per-note MPE pitch-bend/timbre/pressure, zero-duration guards, `MAX_EVENTS_PER_CLIP = 65536`, and O(N) same-`(channel, note)` non-overlap enforcement.
- **Quantize & Swing Engine (`quantize`)**:
  - Grid divisions `1/1`..`1/64` (`Straight`, `Triplet`, `Dotted`), strength `[0.0, 1.0]`, and MPC-style swing `[0.0, 0.75]` via overflow-safe integer `quantize_tick_swung_checked`.
- **Bar / Beat / Tala Transport & Tempo Map (`transport`)**:
  - `TransportState` (`Stopped`, `Playing`, `Paused`, `Recording`), cycle loop region (`loop_start_tick < loop_end_tick`), validated time signatures (`den in {1,2,4,8,16,32}`), Indian *Tala* presets (`Teental`, `Jhaptaal`, `Rupak`, `Adi`, `Ektaal`, `Dadra`, `Keherwa`, and `Custom`), and piecewise-constant / linear-ramp `TempoMap` (`tempo_bpm in [20.0, 400.0]`, `sample_rate in [8000.0, 384000.0]`).
- **Sample-Accurate Block Scheduler (`Timeline.schedule_block`)**:
  - Emits sample-accurate `[0, block_frames)` `NoteOn`, `NoteOff`, `AutomationValue`, `AudioSlice`, `LoopWrap`, and `TalaMarker` events across tempo changes and loop wrap boundaries with transactional fail-closed atomicity.
- **Hardening & Pure Capabilities**:
  - Pure stdlib only (zero runtime deps, zero `re` / CWE-1333, zero `eval`/`exec`/`pickle`/`ctypes`), explicit `bool` rejection, `OverflowError` guards for huge ints, checked `u64`/`i64`/`u32`/`u16`/`u8` bounds, and FTZ canonicalization (`1.0e-30`, `-0.0 -> +0.0`).
  - Declares zero OS capabilities (`[]`) in `required_capabilities.json` and mirrors `daw-timeline.warrant`.
