# Changelog

All notable changes to `game-replay-checkpoint` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-15

### Added
- Initial implementation of `game-replay-checkpoint` (`GBL-051` / `ITEM-30`), pure Tier 0 deterministic replay log, versioned binary wire codec (`GRC1` v1), and SHA-256-integrity checkpoint ring.
- `ReplayHeader` with `GameClockConfig` integration (`from_clock_config`) and `game-clock` v1 timestep bounds (`1..=10_000_000_000` ns), `max_players` (`1..=8`), and `initial_state_sha256`.
- `ReplayFrame` matching `game-input-frame`'s 64-button / 16-axis (`-32767..=32767`) v1 contract with optional compact `state_digest_sha256` and bidirectional conversion helpers (`from_action_frame`, `to_input_state`, `to_action_frame`).
- Pre-allocated `ReplayLog` (`<= 65_536` frames) enforcing non-decreasing ticks, unique `(tick, player_id)`, and `<= max_players` frames per tick with zero hot-loop heap allocation.
- Atomic, zero-allocation `encode_replay_into` and `decode_replay_into` codec bounded to `MAX_WIRE_BYTES = 4 MiB` with trailing FIPS 180-4 SHA-256 verification (`CWE-345`).
- Pre-allocated flat-buffer `CheckpointStore` (`<= 64` slots x `<= 262_144` bytes) with SHA-256 verification on load, `latest_at_or_before` seek, `truncate_after`, `clear_reset`, and `verify_desync`.
- Formal Warrant specification `code/specs/game-replay-checkpoint.warrant` (`VER04m`).
- Conformance, hostile-input (CWE-345/400/20/190 + 2,000-case fuzz campaign), `CountingAllocator` microbenchmark (`VER07`), and runtime capability (`VER08b`) test suites.
