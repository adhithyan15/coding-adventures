# Changelog

All notable changes to `behavior-tree2d` will be documented in this file.

## [0.1.0] - 2026-12-31

### Added
- Initial implementation of `behavior-tree2d` (ITEM-50):
  - Fixed-capacity `BehaviorTree` (`MAX_NODES = 64`, `MAX_DEPTH = 16`, `MAX_VISIT_BUDGET = 128`, `MAX_BLACKBOARD_KEYS = 32`)
  - Node kinds: `Sequence`, `Selector`, `Inverter`, `Repeat(u16)`, `Cooldown(u32)`, `Condition(key, op, rhs)`, `Action(action_id)`
  - Pure-integer `Blackboard` (`i32` slots `0..32`, canonical `PartialEq`/`Eq` over live state)
  - Iterative `validate()` and `tick()` with strict `CWE-835` cycle, self-loop, shared-node, unreachable-node, depth, and visit-budget guards
  - Overflow-safe `Cooldown` arithmetic (`saturating_add`, `u32::MAX` safe)
  - Canonical `GBT1` little-endian binary codec (`encode_tree`, `decode_tree`, `from_snapshot`, `tree_digest`) with trailing SHA-256 checksum and atomic destination preservation on decode error
  - Warrant `v1` specification (`code/specs/behavior-tree2d.warrant`) and full conformance, hostile-input (>=2,600-case fuzz), zero-allocation TAP 14 microbenchmark, and runtime capability conformance suites
