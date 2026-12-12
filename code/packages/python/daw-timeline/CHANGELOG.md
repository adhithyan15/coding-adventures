# Changelog

All notable changes to `coding-adventures-daw-timeline` will be documented in this file.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - 2026-11-29

### Added
- Pure Python **DAW04** port of `daw-timeline`:
  - Non-destructive arrangement `Timeline` (`MAX_TRACKS = 128`, `MAX_CLIPS = 8192`) with `Audio`, `Midi`, `Instrument`, and `Automation` tracks, mute/solo-in-place, `NonOverlapping` / `Layered` placement policies, and `split_clip` / `trim_clip` / `slip_clip` / `set_clip_loop` operations leaving source buffers untouched.
  - Piano-roll MIDI/MPE `NoteEvent` & `MidiClip` (`MAX_EVENTS_PER_CLIP = 65536`) with zero-duration guards, MPE pitch-bend/timbre/pressure canonicalization, and same-`(channel, note)` non-overlap enforcement.
  - Deterministic `1/1`..`1/64` (`Straight`/`Triplet`/`Dotted`) quantize & MPC-style swing engine (`strength in [0.0, 1.0]`, `swing in [0.0, 0.75]`) with overflow-safe integer math.
  - Bar/beat/tick & Indian *Tala* transport (`Teental`, `Jhaptaal`, `Rupak`, `Adi`, `Ektaal`, `Dadra`, `Keherwa`, `Custom`), validated power-of-two time signatures, cycle loop region, and piecewise-constant/linear-ramp `TempoMap` (`tempo_bpm in [20.0, 400.0]`, `sample_rate in [8000.0, 384000.0]`).
  - Sample-accurate transactional block scheduler (`schedule_block` / `advance_block`).
  - Zero-CVE hostile-input suite (`tests/test_hostile_inputs.py`), inline SplitMix64 PBT suite (`tests/test_pbt.py`), and unit/parity tests.
