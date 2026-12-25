# Changelog

All notable changes to `dialogue-quest-vm` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-23

### Added
- Initial implementation of `ITEM-41` (`dialogue-quest-vm`): pure-integer, zero-alloc-hot-loop branching dialogue graph, quest flag/counter store, and `GDQ1` binary wire codec.
- Bounded `QuestState` (`MAX_FLAGS = 256` packed `[u64; 4]`, `MAX_COUNTERS = 64` `i32` saturating counters), `Condition`, `Effect`, and `state_digest()`.
- Bounded `DialogueGraph` (`MAX_NODES = 256`, `MAX_CHOICES_PER_NODE = 6`, `MAX_EFFECTS_PER_STEP = 4`, `MAX_TEXT_LEN = 128` printable ASCII) and `DialogueRunner` (`start`, `available_choices`, `choose`, `MAX_AUTO_HOPS = 16`).
- Canonical little-endian `GDQ1` wire codec (`encode` / `decode`) with trailing SHA-256 integrity digest and two-pass atomic destination preservation.
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/dialogue-quest-vm.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
