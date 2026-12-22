# Changelog — hardware-vm

## Unreleased

### Changed (VER31 F8, slice 2)

- No source change. `hdl-ir` 0.2.0 dropped `serde` / `serde_json`, so this
  crate now has no third-party runtime dependency.

### Changed (VER31 F8, slice 1)

- No source change. `gate-netlist-format` 0.3.0 dropped `serde` / `serde_json`
  (hand-written JSON over the in-repo `coding_adventures_bounded_json`), so the
  HNL simulator no longer inherits them through its netlist type. The HIR
  simulator still reaches `serde` / `serde_json` through `hdl-ir`; that is the
  next F8 slice.

## [0.2.0] — 2026-12-07

### Fixed (security review round 2: LOW/INFO findings)

- `reset()` raises the poison flag while it mutates, like every other writer:
  a panic inside its settle (only a user-defined `Lane` can panic) used to
  leave a half-settled simulator answering reads with `Ok` (LOW-1).
- Edge timing within one write now follows HNLF s1.5: the non-clock bits of the
  write are applied and settled first, then the clock edge samples
  `R ? 0 : S ? 1 : D`.  Before, a write that released `R` (or changed `D`) and
  raised the clock in the same port sampled the old values, disagreeing with
  the reference model (INFO-1).  The edge-time mask comment was wrong for that
  case and is rewritten.
- The 2n/n wall-clock ratio checks re-measure up to three times before failing:
  under CPU contention a linear step measured x3.1 to x5.1 (LOW-2).  A
  quadratic step is about x4 on every attempt, and the exact `work()`
  assertions stay the hard check.
- Docs: `load_state_named` also clears `Poisoned`; `state()` is infallible and
  may return stale values after an interrupted call (INFO-3).

### Changed (security review round 2: semantic narrowing)

- **State-independent asynchronous controls.** `new` now rejects with
  `HnlError::Unsupported` any flip-flop whose `R` or `S` pin is not a function
  of constants and non-clock primary inputs only (HNLF s1.4, VER18 s3.5).
  *Why:* a flop held in reset leaked `D` into `Q` at a clock edge (and a
  loaded value in `load_state`); another flop's sticky set/reset then latched
  the transient, so the outcome depended on instance order or on an inserted
  `BUF` (`DFF_R` A with `R=rst`, `DFF_S` B with `S=Q_A`: `rst=1; tick` gave
  `qb=1` in 3 of 4 orderings, expected `(0,0)`).  With state-independent
  controls the effective state is `q_eff = R ? 0 : S ? 1 : Q`, a pure
  function, so no iteration is needed.  This is a deliberate narrowing: the
  earlier draft accepted such designs.
- `settle` is a single pass (evaluate, mask every async flop, re-evaluate).
  The clock-edge update applies `nq = R ? 0 : S ? 1 : sampled D`;
  `load_state` stores the masked value.
- Removed `HnlError::Unstable` and the `MAX_SETTLE_WORK` budget (both
  unreachable now).  `HnlError::LimitExceeded` is kept as a *reserved* variant
  that nothing returns, so callers matching on it still compile.
- `new` also rejects duplicate flip-flop instance names (L2), a net named like
  a port (L3), and every `validate()` warning, such as an undriven output
  (I2); previously these were silently accepted.
- Error text: every character outside printable ASCII is escaped (adds
  U+2028/2029, U+061C, U+2060, U+00AD, U+FFF9, tag characters), and the cap is
  applied to the escaped output (L5); `MAX_ERROR_CHARS` now bounds the
  displayed length exactly (the truncation marker is `...`).
- Documented `Lane::lane(k >= LANES) == false` on the trait (I1).
- Tests: the `cwe407_*` wall-clock bounds (30-60 s) are replaced by operation
  counts and a 2n/n scaling ratio; the vacuous post-`Unstable` test and the
  read-and-discard lane test were rewritten; the benchmark now has behavioural
  asserts and `BUILD`/`BUILD_windows` run it in release.  Stale 1M-cell /
  8M-bit / 65 536 figures in comments and the README were corrected, and the
  scale-test memory figure was re-measured (182 MB, 0.97 s).

### Added (round 2)

- `HnlSimulatorG::reset()` (power-up state; clears poisoning), the sticky
  `HnlError::Poisoned` state (L6), and `HnlSimulatorG::work()`.
- `tests/test_hnl_async_controls.rs`: the reviewer's glitch, cross-coupled
  and shadowing reproducers, the HNLF s1.5 `q_eff` table row by row, and the
  poisoning behaviour with a panicking `Lane`.

### Changed

- Aligned with the tightened `gate-netlist-format` limits (`MAX_FLAT_CELLS`
  100k, `MAX_WIDTH` 4 096, `MAX_HIER_DEPTH` 64; owner decision: limits sized
  to about 10x need). The scale and recursion tests use the format's constants
  rather than hard-coded sizes. The async-chain helper uses one 1-bit net per
  link, because a single bus can no longer be wider than 4 096. Hierarchy
  tests now run on a 256 KiB stack, since the format's flatten is iterative.
  The measured worst case is about 1 s and 182 MB at 100k cells (re-measured
  in round 2 after freeing the first design before building the second), down
  from about 8 s and 1.85 GiB at 1M.
- `Direction` is `Copy` in the format, so a redundant `.clone()` was removed.

### Added

- `hnl` module: cycle-accurate HNL simulator with flip-flops (#21017).
  `HnlSimulator` (one simulation) and `HnlSimulator64` (64 lanes) over a shared
  generic engine `HnlSimulatorG<L: Lane>`; `new`, `set_input`,
  `set_input_lanes`, `tick`, `read`, `read_lane(s)`, `cell_count`,
  `flop_count`; typed `HnlError`.
- Hierarchy is flattened with `Netlist::flatten()` and checked with `validate()`.
- Levelized combinational evaluation, two-phase flop update, async R/S.
- State access: `flop_names`, `state`, `load_state`, `load_state_named` (async R/S override loaded values).
- Depends on `gate-netlist-format`.
- 20 integration tests plus an ignored 1,000-cell x 10,000-cycle benchmark.

### Security and quality gates (#21017, ING00 section 9)

- **G-sec:** `#![forbid(unsafe_code)]`; `required_capabilities.json` (no
  capabilities); generated `src/capabilities.rs`; committed
  `effect_certificate.json`; capability analyzer lines (`--dir .`,
  `--check-module`, `--verify-cert`) in `BUILD` and `BUILD_windows`.
- **G2:** `tests/hostile_*.rs`, one group per applicable weakness class of
  registry v2 (CWE-20, 400/770/407, 674, 190/704, injection and encoding,
  362/367, memory safety), plus a seeded fuzz test with an independent
  reference model, a 64-lane-equals-64-scalar differential, and struct and JSON
  mutation (`HNL_FUZZ_ITERS` for long soaks).  Max-cell (100k) scale test (ignored in
  debug, run in release by `BUILD`).
- **G3:** `tests/test_integration.rs`: JSON -> `from_json` -> `validate` ->
  `HnlSimulator` on a hierarchical 4-bit counter, checked cycle by cycle against
  an integer model, scalar and 64-lane.
- **G1:** `src/hnl.rs` line coverage 98.12%, branch coverage 100.00% (LLVM
  instrumentation); commands, unreachable code and the weakness matrix are in
  the README.
- Unit tests for the private `levelize` and `sanitize`.
- README: Quality gates, Weakness matrix, loop and allocation audit, `OBSERVED:`
  list.

### Fixed

- **CWE-407:** the per-flop "is CLK a top-level input?" check scanned every
  signal for every flop (O(flops x signals)); it is now a precomputed
  input-bit table.  `load_state_named` was O(names x flops); it now uses a
  flop-name index built once.
- **CWE-400:** `settle` could spend `passes x cells` (quadratic) on a hostile
  asynchronous R/S chain.  A work budget, `MAX_SETTLE_WORK` (50M cell
  evaluations), now returns the new `HnlError::LimitExceeded`.
- **CWE-117/116:** `HnlError`'s `Display` put raw netlist and caller names into
  messages (`{name}`, instance names in `DerivedClock`/`Unsupported`/`Invalid`).
  Every message is now escaped (control and bidi characters as `\u{..}`) and
  capped at `MAX_ERROR_CHARS` (512).
- **CWE-704/190:** `Lane::lane(k)` for `u64` shifted by an unchecked `k`
  (panic in debug builds for `k >= 64`); lanes that do not exist now read 0.

### Changed

- New public items: `hnl::MAX_SETTLE_WORK`, `hnl::MAX_ERROR_CHARS`,
  `HnlError::LimitExceeded`.  `code/specs/hardware-vm.md` updated to match.
- `cargo fmt` applied to the crate (formatting-only changes in `eval.rs`,
  `tests/test_hardware_vm.rs`, `tests/test_hnl.rs`).

## [0.1.0] — 2026-06-13

### Added

- `HardwareVm::new(hir)` — constructs and bootstraps the simulator from an HIR document
- Sensitivity-map construction from `ContAssign` RHS expressions
- Cascade re-evaluation on input change (event-driven, stops at quiescence)
- `set_input` / `read` — drive inputs and read any signal
- `force` / `release` — debug override for any signal
- `subscribe` — register `Fn(&Event) + Send + 'static` value-change callbacks
- `stats()` — returns `RunResult` with event count, cont-assign run count, final time
- `eval` module: `evaluate()` (full expression evaluator) + `referenced_signals()`
- Supported operators: all arithmetic, bitwise, logical, comparison, reduction, shift, exponentiation
- 11 integration tests covering adder, AND gate, truth tables, force/release, subscribers, stats
- 1 doc-test in `lib.rs`
