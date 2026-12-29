## Unreleased - 2026-12-26 - value type coverage test

New `tests/spec_coverage.rs` (LANG110 SM20a) checks the other direction from
`spec_transcription.rs`: every `ValueType` variant has a sample, every byte is
claimed by exactly one variant or none, and the specification's entries that
this crate has no constant for are listed. The README describes both tests.

