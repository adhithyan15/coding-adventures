# Changelog

All notable changes to `game-rollback-net` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-20

### Added
- Initial implementation of `game-rollback-net` (`GBL-052` / `ITEM-34`), pure Tier 0 deterministic bounded rollback & input-prediction state machine and `GRB1` desync checksum codec over `game-replay-checkpoint` (`GBL-051`) and `game-input-frame` (`GBL-050`).
- `RollbackConfig` and Warrant-aligned validators (`validate_player_count`, `validate_rollback_window`, `validate_input_delay`, `validate_state_size`, `validate_resim_limit`, `validate_receive_tick`, `validate_player_mask`, `validate_sync_packet_len`).
- Zero-allocation-hot-loop `RollbackSession` with pre-allocated `CheckpointStore`, per-player input rings, repeat-last-confirmed `predict_input`, equivocation detection (`ConflictingConfirmedInput`), bounded anti-amplification resimulation (`RollbackSim` / `step_with_sim` and explicit `RollbackAction` / `plan_resimulation` / `advance_frame`), and deterministic telemetry.
- Fixed 79-byte little-endian `GRB1` v1 `SyncChecksum` wire codec (`encode_into`, `encode_array`, `decode`, `verify_peer_checksum`, `verify_session_peer_checksum`) with constant-time SHA-256 verification.
- Formal Warrant specification `code/specs/game-rollback-net.warrant` (`VER04m`).
- Conformance, hostile-input (CWE-20/190/345/400/835 + 3,000-case fuzz campaign), `CountingAllocator` microbenchmark (`VER07`), and runtime capability (`VER08b`) test suites.
