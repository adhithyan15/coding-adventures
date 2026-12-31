# Changelog

All notable changes to `turn-combat2d` are documented in this file.

## [0.1.0] - 2026-12-31

### Added
- Initial Tier 0 pure-integer 2D turn-based / ATB combat engine (`#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero floats, zero panics).
- Fixed-capacity `EncounterState` (`MAX_UNITS = 16`, `MAX_STATUSES_PER_UNIT = 8`, `MAX_ELEMENTS = 8`) with `0 B` heap allocation on the hot path and clean `PartialEq`/`Eq` over live units and statuses.
- Deterministic ATB / speed-tie-broken turn-order scheduler (`advance_to_next_turn`, `next_actor`).
- Pure-integer combat resolution (`resolve_attack`, `resolve_skill`) with `checked_*`/`saturating_*` arithmetic and deterministic permille (`0..=10_000`) hit, crit, and elemental multipliers.
- Bounded status-effect application, stacking/refreshing, and tick decay (`apply_status`, `tick_statuses`).
- Canonical little-endian `GTC1` binary snapshot codec (`encode_encounter`, `decode_encounter`, `from_snapshot`) with trailing SHA-256 checksum, atomic destination preservation on decode error, and `encounter_digest()`.
- Warrant `v0` specification (`code/specs/turn-combat2d.warrant`), capability manifest, effect certificate, assurance profile/report, and full conformance, hostile-input (>=2,500-case fuzz), microbenchmark (`0 B` alloc), and runtime capability tests.
