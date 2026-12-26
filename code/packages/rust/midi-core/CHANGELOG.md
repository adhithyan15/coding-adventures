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

- Initial **DAW03** implementation of `midi-core`:
  - Strict 4-byte VLQ codec (`encode_vlq`, `encode_vlq_into`, `decode_vlq`, `decode_vlq_checked`).
  - SMF Type 0 / 1 / 2 iterative parser & encoder (`parse_smf`, `encode_smf`) with strict running-status clearing on SysEx/Meta, `EndOfTrack` validation, and upfront CWE-400/125/835 bounds.
  - MIDI 1.0 Channel Voice / SysEx / Meta types (`ChannelMessage`, `MetaEvent`, `MidiEvent`), MPE Lower/Upper Zone configuration (`MpeConfiguration`), `MpeProcessor` (per-note 14-bit pitch-bend, CC74 slide, channel pressure, RPN 0x0006/0x0000), exact `mpe_pitch_bend_cents_x1000`, and *meend*/*gamaka* trajectory generator (`encode_meend_glide`).
  - Exact `u64`/`u128` `TempoMap` and checked tick <-> microsecond / sample conversion helpers.
  - Zero-CVE hostile-input suite (`tests/test_hostile_inputs.rs`), inline SplitMix64 PBT suite (`tests/test_pbt.rs`), and full `VER01`/`VER04h`/`VER15` Warrant evidence adoption.
