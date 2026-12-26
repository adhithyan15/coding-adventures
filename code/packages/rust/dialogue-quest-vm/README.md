# dialogue-quest-vm

Pure, deterministic, 100% integer (zero `f32`/`f64`/`libm`), zero-heap-allocation-hot-loop branching dialogue graph, quest flag/counter store, and `GDQ1` binary wire codec (`ITEM-41`).

---

## Overview

1. **Bounded Quest Flag & Counter Store (`QuestState`, `Condition`, `Effect`):**
   - `MAX_FLAGS = 256` boolean flags packed into `[u64; 4]` bitsets.
   - `MAX_COUNTERS = 64` `i32` integer counters with `saturating_add` (`CWE-190`) and atomic `apply_all`.
   - Pure-integer predicates (`Always`, `FlagSet`, `FlagClear`, `CounterEq`, `CounterGe`, `CounterLt`) and effects (`SetFlag`, `ClearFlag`, `AddCounter`, `SetCounter`).
   - Deterministic `state_digest()` via `coding_adventures_sha256`.
2. **Bounded Branching Dialogue Graph (`DialogueGraph`, `DialogueNode`, `Choice`, `DialogueRunner`):**
   - Up to `MAX_NODES = 256`, `MAX_CHOICES_PER_NODE = 6`, `MAX_EFFECTS_PER_STEP = 4`, and `MAX_TEXT_LEN = 128` printable ASCII bytes (`0x20..=0x7E`, `CWE-117`).
   - `DialogueRunner::start`, `available_choices`, and `choose` enforce `MAX_AUTO_HOPS = 16` (`CWE-835`) and perform **0 B** heap allocation.
3. **Canonical `GDQ1` Binary Wire Codec (`encode`, `decode`):**
   - Little-endian framing (`GDQ1` magic, version `1`, `QuestState`, nodes) with trailing 32-byte `SHA-256` integrity digest (`CWE-345`) and two-pass atomic destination preservation on any error.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; zero filesystem, network, clock, process, environment, or thread access.
- **`CAP002` (Zero Unsafe):** `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]`.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.

---

## Testing

```text
cargo fmt -p dialogue-quest-vm -- --check
cargo clippy --locked -p dialogue-quest-vm --all-targets -- -D warnings
cargo test --locked -p dialogue-quest-vm
cargo test --locked -p dialogue-quest-vm --release
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
