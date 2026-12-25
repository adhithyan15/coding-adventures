# Changelog

All notable changes to `indian-music-theory` will be documented in this file.

## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). All three BUILD fronts now run the monkey-patch policy
  scoped to this package, and its CI-S16 allowlist entry is deleted.
  Verdicts and TAP output are unchanged.

## Unreleased

- Regenerate the source-bound Warrant evidence harness for the shared manifest writer contract: requested manifest write failures now produce exit status 1 after complete TAP output.

## 0.1.0

- Added `code/specs/IND01-indian-music-theory-shruti-raga-tala.md`, `code/specs/indian-music-theory.warrant`, and local `indian-music-theory.warrant`.
- Implemented self-contained, zero-dependency, `#![forbid(unsafe_code)]` modules: `error.rs`, `shruti.rs`, `scl.rs`, `raga.rs`, `tala.rs`, `ornament.rs`, `mpe.rs`, `capabilities.rs`, and `lib.rs`.
- Added hostile input tests (`tests/test_hostile_inputs.rs`), SplitMix64 property-based tests (`tests/test_pbt.rs`), and full `VER01`/`VER04h`/`VER15` control-plane evidence (`evidence.bindings`, `tests/generated/warrant_evidence.rs`, `code/specs/fixtures/indian-music-theory-warrant-v2/`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`, `evidence/proof-manifest.json`, `evidence/test-manifest.json`).
