# Changelog

## 0.1.0

- Initial **AUD08** implementation of `audio-routing-graph`:
  - Strictly headless, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-capability (`"capabilities": []`) Audio/MIDI/Sidechain DAG routing graph (`MAX_NODES = 512`, `MAX_EDGES = 4096`, `MAX_PORTS_PER_NODE = 64`, `MAX_CHANNELS = 16`).
  - Deterministic iterative Kahn topological sort with min-`NodeId` tie-breaking, iterative cycle reachability check on incremental edge insertion (zero recursion **CWE-674**, zero `O(N^2)` full-graph clones).
  - Exact longest-path Automatic Plugin Delay Compensation (PDC) solver (`MAX_LATENCY_SAMPLES = 1_048_576`, checked `u64`/`u128` arithmetic **CWE-190**), per-branch delay compensation (`target_arrival - (src_arrival + src_latency)`), per-sink alignment delay, bounded [`DelayLine`] ring buffers, and [`DryWetAligner`] helpers.
  - Sample-accurate [`AutomationLane`] (`MAX_AUTOMATION_POINTS = 65_536`) supporting `Step`, `Linear`, safe-clamped `Exponential` and `Logarithmic`, and bounded iterative `CubicBezier` (`MAX_BEZIER_ITERATIONS = 64`, **CWE-835**) with non-finite rejection (**CWE-20**) and FTZ canonicalization (`1.0e-30`).
  - Direct `&mut WorkBudget` charging (never rolled back on `Err`), upfront `check_available`, and cumulative `MAX_ALLOC_BYTES` (`128 MiB`) tracking.
  - Exact-domain Warrant v1 contract (`code/specs/audio-routing-graph.warrant`) bound via `evidence.bindings`, zero-CVE hostile-input suite (`tests/test_hostile_inputs.rs`), deterministic SplitMix64 PBT suite (`tests/test_pbt.rs`), `VER08b` runtime capability gate (`tests/runtime_capability.rs`), and full `VER01`/`VER04h`/`VER15` artifacts.
