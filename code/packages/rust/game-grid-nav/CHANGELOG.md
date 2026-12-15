# Changelog

All notable changes to `game-grid-nav` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-15

### Added
- Initial implementation of `GBL-054: game-grid-nav` pure 100% integer, zero-alloc-hot-loop deterministic 2D grid navigation crate (`#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, `"capabilities": []`).
- Bounded `NavGrid` (`1..=256` dimensions, `<= 65_536` cells, per-cell cost `0..=10_000`) with `NavCoord`, `get_cost`, `is_passable`, `set_cost`, and zero-alloc `fill_cost`.
- Reusable `NavScratch` workspace using generation-stamped `seen_gen`/`closed_gen` arrays (with zero-alloc `u32::MAX` wrap clear) and an indexed binary min-heap (`(f_score, h_score, g_score, y, x)` tie-breaking).
- Deterministic `find_path_into` supporting `NavAlgorithm::{Bfs, Dijkstra, AStar}` and `Topology::{Cardinal4, Octile8NoCornerCut, Octile8AllowCornerCut}` with exact integer fixed-point costs (`* 10` cardinal, `* 14` diagonal), admissible integer heuristics, `max_expansions <= 65_536` `CWE-835` caps, and atomic `out_path` validation.
- Zero-alloc multi-goal Dijkstra `compute_distance_field_into` and `next_step_from_distance_field`.
- Verification suites: `tests/conformance.rs` (240-grid independent Bellman-Ford oracle), `tests/hostile_inputs.rs` (`CWE-20`/`190`/`400`/`835` regressions + seeded 2,000-case fuzz campaign), `tests/microbenchmarks.rs` (TAP 14 `CountingAllocator` zero-alloc proof + sabotage check), and `tests/runtime_capability.rs` (`VER08b` compact Phase A setup).
- Formal verification & assurance artifacts: `code/specs/game-grid-nav.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, and `assurance_report.json`.
