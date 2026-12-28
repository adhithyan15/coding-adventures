# Changelog

## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). Both BUILD fronts now run the monkey-patch policy scoped
  to this package, and its CI-S16 allowlist entry is deleted.
  Verdicts and TAP output are unchanged.

## Unreleased

- Regenerate the source-bound Warrant evidence harness for the shared manifest writer contract: requested manifest write failures now produce exit status 1 after complete TAP output.

## 0.1.0

- Initial **DAW04** implementation of `daw-timeline`:
  - Non-destructive arrangement `Timeline` (`MAX_TRACKS = 128`, `MAX_CLIPS = 8192`) with `Audio`, `Midi`, `Instrument`, and `Automation` tracks, mute/solo-in-place, `NonOverlapping` / `Layered` placement policies, and `split_clip` / `trim_clip` / `slip_clip` / `set_clip_loop` operations leaving source buffers untouched.
  - Piano-roll MIDI/MPE `NoteEvent` & `MidiClip` (`MAX_EVENTS_PER_CLIP = 65536`) with zero-duration guards, MPE pitch-bend/timbre/pressure canonicalization, and same-`(channel, note)` non-overlap enforcement.
  - Deterministic `1/1`..`1/64` (`Straight`/`Triplet`/`Dotted`) quantize & MPC-style swing engine (`strength in [0.0, 1.0]`, `swing in [0.0, 0.75]`) with overflow-safe integer math.
  - Bar/beat/tick & Indian *Tala* transport (`Teental`, `Jhaptaal`, `Rupak`, `Adi`, `Ektaal`, `Dadra`, `Keherwa`, `Custom`), validated power-of-two time signatures, cycle loop region, and piecewise-constant/linear-ramp `TempoMap` (`tempo_bpm in [20.0, 400.0]`, `sample_rate in [8000.0, 384000.0]`).
  - Zero-allocation, transactional sample-accurate block scheduler (`schedule_block` / `advance_block`).
  - The real-time allocation regression uses the shared thread-local counting allocator, requires an installed counter and zero allocations/bytes around the unchanged scheduler calls, and includes same-thread positive and foreign-thread isolation controls. This prevents unrelated test-thread allocations from affecting the scheduler result.
  - Zero-CVE hostile-input suite (`tests/test_hostile_inputs.rs`), inline SplitMix64 PBT suite (`tests/test_pbt.rs`), `VER08b` runtime capability gate (`tests/runtime_capability.rs`), and full `VER01`/`VER04h`/`VER04r`/`VER15` Warrant evidence + v2 corpus adoption.
