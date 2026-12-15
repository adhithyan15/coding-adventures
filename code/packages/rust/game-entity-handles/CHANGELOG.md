# Changelog

All notable changes to `game-entity-handles` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-15

### Added
- Initial implementation of Phase 3 Brick 1 (`GBL-053`: `game-entity-handles`), pure Tier 0 (`"capabilities": []`) entity handle allocator, sparse-set component store, and deterministic tick scheduler.
- Compact `EntityId` (`slot: u32`, `generation: u32`) with `to_u64()` / `from_u64()` wire encoding rejecting `generation == 0` sentinels.
- Bounded `EntityAllocator` (`<= MAX_ENTITIES = 65_536`) with deterministic LIFO reuse policy, `u32::MAX` permanent slot retirement (`CWE-190` / `CWE-416`), zero-alloc `clear_reset()`, and deterministic ascending-slot `iter_alive()`.
- Pre-allocated `SparseSet<T>` (`<= MAX_ENTITIES`) with O(1) `insert`, `get`, `get_mut`, `remove` (swap-remove), `contains`, `prune_stale`, and atomic `insert_batch`.
- Bounded `TickScheduler` (`<= MAX_SYSTEMS = 256`) maintaining strict canonical `(stage, priority, system_id)` order with zero-alloc atomic `plan_tick(tick, out_ids)`.
- Verification suites: `tests/conformance.rs`, `tests/hostile_inputs.rs` (`#![forbid(unsafe_code)]`, atomic rollback assertions, and seeded 2,000-case hostile fuzz campaign), `tests/microbenchmarks.rs` (`CountingAllocator` zero-alloc TAP 14 + sabotage detection), and `tests/runtime_capability.rs` (`VER08b` compact Phase A setup).
- Formal verification & assurance artifacts: `code/specs/game-entity-handles.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, and `assurance_report.json`.
