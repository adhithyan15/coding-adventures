# `hnl-builder`

A chip-generic Rust kit for writing **gate netlists** (HNL, see
[`gate-netlist-format`](../gate-netlist-format)) without hand-writing JSON or
net names.  It is the Rust successor to the Python netlist builder used for the
first Ingot-4 CPU, and is meant to be reused by every later chip (Ingot-8, a
tiny GPU, ...).  It contains **no chip-specific code**: instruction encodings
belong to the chip crates that use it.

Two layers:

| layer | what it gives you |
|---|---|
| `NetlistBuilder` (`builder`) | ports, wires, every built-in gate, n-ary gate trees, muxes, flip-flops with pre-allocated feedback outputs, sub-modules (hierarchy), deterministic names, `finish()` |
| `datapath` | width/depth-parametric blocks: half/full/ripple adders, incrementer, decrementer, subtractor, equality, zero detect, mux trees, decoders, registers, register files, up-counters (PC), LIFO stacks. Each is an **inline** function, a **module** definition and an **instance** helper |

Bit order everywhere is **LSB first** (`bus[0]` is bit 0).

> **Bit-order caution.**  `gate_netlist_format::NetSlice::range(msb, lsb)`
> returns its bits MSB-first, contradicting the spec's "`bits[i]` is pin bit
> `i`".  This crate never calls it; every slice it emits is an explicit
> LSB-first list.

## A 4-bit counter in ~10 lines

```rust
use hnl_builder::{datapath, NetlistBuilder};

let mut b = NetlistBuilder::new("counter4");
let clk = b.input("clk", 1)[0];
let rst = b.input("rst", 1)[0];
let en = b.input("en", 1)[0];
let load = b.konst(false);
let zero = b.konst_bus(0, 4);
let (q, _carry) = datapath::up_counter(&mut b, &zero, load, en, clk, rst);
b.output_bus("q", &q);
let netlist = b.finish().expect("valid build");   // Err(BuildError) on misuse
assert!(netlist.validate().ok());
```

Feedback (a value that depends on its own flop) uses a pre-allocated output:

```rust
let q = b.wires("q", 4);                       // 1. allocate the Qs
let (d, _) = datapath::incrementer(&mut b, &q, one);   // 2. use them
b.dff_r_bus_into(&d, clk, rst, &q);            // 3. close the loop
```

Hierarchy:

```rust
b.define_module("inv2", |m| { let i = m.input("i", 2); let n = m.not_bus(&i); m.output_bus("o", &n); });
let o = b.instance("u_inv", "inv2", &[("i", &a)]);
let y = b.out_bus(&o, "o");
```

`finish()` renames driver wires to output-port bits (no extra `BUF`), inserting
`BUF` only for an input feeding an output, one wire feeding several outputs, or
a bit that is already an output.  Names are `{hint}_{n}` (per-hint counter), so
building twice gives identical names.  (`Netlist` stores its modules and pin
maps in `HashMap`s, whose JSON key order is randomised per process; compare
through `serde_json::Value` for byte-stable text.)

## Datapath blocks and cell counts

Flattened cell counts (`cargo run -p hnl-builder --example cell_counts`);
formulas are asserted by the tests.

| block | configuration | cells | formula |
|---|---|---:|---|
| ripple adder | W = 4 / 8 / 16 | 20 / 40 / 80 | 5W (full adder = 2 XOR2 + 2 AND2 + OR2) |
| subtractor (add-invert) | W = 8 | 50 | 6W + 2 |
| incrementer | W = 8 | 16 | 2W (half adders) |
| decrementer | W | 3W | |
| equality | W = 8 | 11 | W XNOR2 + AND tree |
| mux tree | N=8, W=4 / N=16, W=8 | 28 / 120 | (N-1)W MUX2 |
| decoder + enable | 2 / 3 / 4 select bits | 6 / 11 / 36 | shared inverters + one AND per output |
| register (we, reset) | W = 4 | 8 | 2W (MUX2 + DFF_R per bit) |
| register file | 8x4, 1R1W | 103 | |
| | 16x4, 2R1W | 284 | |
| | 16x8, 2R1W | 532 | |
| up-counter (load/en/reset) | W = 4 / 12 | 16 / 48 | 4W |
| LIFO stack | depth 3 x 12 bits (4004 call stack) | 129 | |
| | depth 4 x 4 / depth 8 x 8 | 68 / 221 | |

Block semantics worth knowing (each is documented with a truth table or
diagram in the source):

* **mux tree**: an out-of-range select (`>= N`) returns the **last** input.
* **decoder**: output `i` is `en AND sel == i`; at most 16 select bits.
* **register file**: reads of an address `>= regs` return the last register;
  writes to such an address are ignored; with several write ports the
  **higher-numbered port wins**; reset clears all registers.
* **up-counter**: reset > load > count > hold; hold is free because the
  incrementer's carry-in *is* the enable.
* **stack**: a ring of `depth` registers and a pointer that wraps modulo
  `depth` (any depth, not just powers of two).  Push moves the pointer up and
  writes the new top; pop moves it down.  There is **no full/empty tracking**:
  pushing when full overwrites the oldest entry and popping when empty wraps,
  exactly like the 4004's 3-deep call stack.  Push beats pop if both are 1.

## Hostile inputs: what cannot go wrong, and the evidence

Widths, depths and names are caller-supplied, so they are treated as hostile.

* **No panics on any public path that takes a size, name or signal.**  The
  builder records the *first* `BuildError` and becomes inert (every later call
  returns a placeholder and allocates nothing); `finish()` returns it.
* **Caps** (`Limits`, defaults, equal to the `gate-netlist-format` constants `MAX_WIDTH`, `MAX_FLAT_CELLS` and `MAX_FLAT_BITS`): width 4 096, flattened cells 100 000, nets
  1 000 000, modules 4 096, module nesting 32, name length 128 bytes; decoder
  select <= 16 bits, register-file ports <= 256.  Hard ceilings
  (`HARD_MAX_*`) clamp even a caller who raises the limits.  Every cap is
  checked **before** the allocation or loop it bounds; size products use
  `checked_mul`/`checked_add`.
* **Amplification is counted, not expanded**: the builder tracks how many
  cells each module flattens to, so "two instances of the previous module"
  repeated 30 times is refused near 2^20 cells instead of producing a netlist
  that `flatten()` cannot digest.
* **Names** match `[A-Za-z_][A-Za-z0-9_]*`; nothing else is ever emitted.
* `#![forbid(unsafe_code)]`; no capabilities (`required_capabilities.json`);
  the committed `effect_certificate.json` is re-verified by every build.

Analyzer output (`coding_adventures_ca_capability_analyzer`):

```text
PASS: package 'rust/hnl-builder' capability check succeeded (7 files scanned)
  WARN: dependency 'gate-netlist-format' is not analyzed by this tool (VER08a G-1)
SUMMARY unsafe_code=absent inline_assembly=absent foreign_linkage=absent ffi=absent unanalyzed_dependencies=1
PASS: src/capabilities.rs is up to date
PASS: effect certificate for 'rust/hnl-builder' verified (label: proved, entry_points: 0, declared_effects: 0)
```

### Weakness matrix (weakness registry v2)

Status vocabulary: `excluded (analyzer)`, `attacked: tested`,
`not applicable` (with reason), `pending: <what closes it>`.  **Nothing here
is claimed "proved"**: the certificate's `proved` label covers only the
effect set (no capabilities, no unsafe), and the bound/arithmetic rows stay
`pending` until the Warrant W1/W2 bound proofs exist.  Every row names the
attack test that runs the attack and asserts what is observed; a blank cell
gives the reason no attack can be expressed.  Test paths are under `tests/`.

| CWE | class | status | attack test |
|---|---|---|---|
| 416 | Use After Free | excluded (analyzer: `unsafe_code=absent`) | `hostile_fuzz::abandoned_midway_builders_drop_cleanly`, `hostile_fuzz::interleaved_builders_with_swapped_signals_never_panic` |
| 787 | Out-of-bounds Write | excluded (analyzer); bounds-checked indexing, no unsafe | `hostile_arith::indexing_is_never_out_of_bounds_after_a_failure`, `hostile_fuzz::random_call_sequences_never_panic` |
| 125 | Out-of-bounds Read | excluded (analyzer); same | same as 787, `hostile_input::unknown_nets_ports_modules_and_foreign_signals` |
| 415 | Double Free | excluded (analyzer) | `hostile_fuzz::abandoned_midway_builders_drop_cleanly` |
| 476 | NULL Pointer Dereference | excluded (analyzer); no raw pointers, lookups return `Option` | `hostile_input::unknown_nets_ports_modules_and_foreign_signals` |
| 190 | Integer Overflow to Buffer Boundary | attacked: tested; pending: Warrant W1/W2 proof that every size computation is checked | `hostile_arith::product_overflow_paths_are_checked`, `hostile_arith::every_block_rejects_huge_parameters_cleanly`, `hostile_arith::mux_tree_cell_count_at_the_boundary` |
| 78 | OS Command Injection | excluded (analyzer: no `proc` capability) | `hostile_input::hostile_names_are_rejected_everywhere_a_name_is_taken` (`$(reboot)`, backticks, `;`) |
| 89 | SQL Injection | not applicable: no SQL engine or query construction | same test (`' OR '1'='1`) |
| 22 | Path Traversal | excluded (analyzer: no `fs` capability) | same test (`../etc/passwd`, `..\windows`) |
| 79 | Cross-Site Scripting | not applicable: no HTML/DOM output | same test (`<script>`) |
| 94 | Code Injection / Eval | excluded (analyzer: compiled, no dynamic eval) | same test (`{{7*7}}`, `__import__('os')`) |
| 116 | Improper Output Encoding | attacked: tested (names restricted to `[A-Za-z0-9_]` before emission; JSON written by serde) | `hostile_input::observed_accepted_names_are_emitted_verbatim_and_stay_data` |
| 117 | Log Injection | excluded (analyzer: no logging capability); error text is escaped and clipped | `hostile_input::observed_error_text_escapes_and_clips_hostile_names` |
| 400 | Uncontrolled Resource Consumption | attacked: tested; pending: Warrant W1/W2 linear step bound | `hostile_resource::cell_cap_stops_work_at_the_limit`, `hostile_resource::huge_blocks_hit_the_documented_cap_before_building_anything`, `hostile_resource::inert_builder_allocates_nothing_more`, `hostile_resource::net_cap_stops_wire_allocation` |
| 409 | Decompression Bomb | not applicable: no decompression; nearest analogue (hierarchy amplification) probed | `hostile_resource::hierarchy_amplification_is_counted_not_expanded` |
| 674 | Uncontrolled Recursion | attacked: tested (generators are loops; user recursion cut off by the depth limit); pending: Warrant W1/W2 proof | `hostile_resource::recursive_generators_are_cut_off_by_the_depth_limit`, `hostile_resource::observed_library_generators_are_iterative` |
| 1333 | ReDoS | excluded (analyzer: no regex, no regex dependency); name validation is a plain character loop | `hostile_input::name_length_boundary` (10 MB name rejected by length) |
| 407 | Inefficient Algorithmic Complexity | attacked: tested; pending: Warrant W1/W2 complexity bound | `hostile_resource::thousands_of_colliding_names_stay_linear_and_unique`, `hostile_resource::near_duplicate_name_storm_is_deterministic`, `hostile_resource::many_outputs_use_constant_time_lookup`, `hostile_resource::wide_instance_outputs_flatten_without_quadratic_scans` |
| 208 | Observable Timing Discrepancy | not applicable: no secret operand exists; a netlist builder processes public structure | (blank: no secret to time) |
| 330 | Insufficiently Random Values | excluded (analyzer: no `rand` capability; fully deterministic, seeds are caller-supplied in tests) | `test_builder::building_twice_gives_identical_json` (determinism probe) |
| 327 | Broken/Risky Crypto Algorithm | not applicable: no cryptography | (blank: no cipher or digest exists) |
| 326 | Inadequate Encryption Strength | not applicable: no encryption or keys | (blank: no key parameter exists) |
| 362 | Race Condition | excluded (analyzer: no `thread` capability); all mutation needs `&mut` | `hostile_fuzz::interleaved_builders_with_swapped_signals_never_panic` (independent builders, no shared state) |
| 367 | TOCTOU | not applicable: no fs or process state | (blank: no external resource is checked or used) |
| 502 | Deserialization of Untrusted Data | not applicable to this crate (it produces netlists, never reads them); the reader in `gate-netlist-format` is probed | `hostile_input::observed_hostile_json_documents_never_panic_the_reader` |
| 1321 | Prototype Pollution | not applicable: Rust has no prototype chain | (blank: language has no such construct) |
| 20 | Improper Input Validation | attacked: tested (every size, name, shape and signal parameter is validated and rejected with `Err`) | `hostile_input::*` (all), `hostile_arith::input_wires_and_konst_bus_across_the_size_ladder`, `hostile_fuzz::*` |
| 843 | Type Confusion | excluded (analyzer: no unsafe, no transmute, no dynamic dispatch); bit vs bus width confusion probed | `hostile_arith::type_confusion_probe_buses_and_bits_are_distinct_types` |
| 704 | Incorrect Type Conversion or Cast | attacked: tested (`usize->u32` index casts guarded by hard ceilings; no `u64` shift past 63); pending: Warrant W1/W2 proof | `hostile_arith::shifts_and_conversions_near_the_edges`, `hostile_resource::hard_ceilings_clamp_limits_a_caller_raises` |

`OBSERVED:` behaviours (asserted, surprising but intended), in
`tests/hostile_*.rs`: error text shows names Debug-escaped and clipped to 64
characters; duplicate *port* names are errors but duplicate *instance names*
are uniquified (`u`, `u_1`, `u_2`); a zero-width port in JSON is
accepted by the reader in `gate-netlist-format` (it bypasses `Port::new`'s
assert); `konst_bus` bits above 63 are zero.

## Quality gates

| gate | status |
|---|---|
| Tests: every block at >= 2 widths/depths vs integer reference models (exhaustive <= 16 input bits, else 10 000+ seeded random vectors; sequential: 10 000 cycles x 64 lanes compared every cycle) | pass |
| Hierarchical vs flattened vs inline simulate identically (incl. random shapes) | pass (`test_props`, `test_arith`, `test_seq`) |
| Property tests: random widths/depths/shapes validate, match documented cell counts, hierarchical == flat | pass (`test_props`; deterministic seeded generators: no property engine applies to a dependency-free Rust crate) |
| Hostile-input attack tests, one group per class, debug and release | pass (`hostile_*`) |
| Integration: builder -> `flatten()` -> `validate()` -> JSON round trip -> `hardware_vm::hnl` simulation | pass (`test_integration`) |
| Line coverage >= 95% (tarpaulin LLVM, as in BUILD; also measured by the instrumented run below) | pass |
| Branch coverage >= 95% (rustc LLVM instrumentation) | pass: **97.0%** (291/300 branches), line **98.9%** (1477/1493), over `src/` excluding the generated `capabilities.rs`; command below |
| clippy `--all-targets -D warnings`, rustdoc `-D warnings` | pass |
| `#![forbid(unsafe_code)]` | pass |
| `required_capabilities.json`: no capabilities; analyzer `--dir`, `--check-module`, `--verify-cert effect_certificate.json` in BUILD and BUILD_windows | pass |
| Purity: no fs/env/time/randomness in the library; seeds are passed in by test callers | pass (analyzer) |

### Measuring branch coverage

```sh
rustup component add llvm-tools   # or use llvm-profdata/llvm-cov from the toolchain
export RUSTC_BOOTSTRAP=1 CARGO_TARGET_DIR=/tmp/hnl-cov
export RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch"
export LLVM_PROFILE_FILE=/tmp/hnl-cov/prof/%p-%m.profraw
cargo test -p hnl-builder
llvm-profdata merge -sparse /tmp/hnl-cov/prof/*.profraw -o /tmp/hnl-cov/all.profdata
llvm-cov report --show-branch-summary --instr-profile=/tmp/hnl-cov/all.profdata \
  $(for f in /tmp/hnl-cov/debug/deps/{test_,hostile_,hnl_builder-}*; do
      [ -x "$f" ] && [ "${f##*.}" != d ] && echo -object $f; done) \
  --sources src/builder.rs src/datapath/arith.rs src/datapath/mod.rs \
            src/datapath/select.rs src/datapath/seq.rs
```

Result: branches 300, missed 9 (97.0%); lines 1493, missed 16 (98.9%).
`tests/test_branches.rs` exists to reach defensive paths (budget exhaustion
at each allocation site, poisoned-builder refusal, module re-definition).

Branches still not taken (9; the identifiable ones are listed; the rest are
per-monomorphisation halves of the same guards), all defensive and
violated internal invariant, not by any caller input:

- `builder.rs` name-collision retry in `fresh_cell_name` (the loop body
  after a failed insert): cell names derive from unique net names, so a
  second probe would need two distinct nets to produce the same cell name.
- `builder.rs` `add_net` returning `None` inside `input` and `wide_net` (two branches):
  the net budget is checked by every caller before the call.
- `builder.rs` `cell_into` `!self.charge(1)` arm: the same budget is
  reserved by the gate wrappers just before, so charge cannot fail there.
- `datapath/select.rs` `_ => DUMMY` in the XOR-reduction `chunks(2)` match:
  `chunks(2)` never yields an empty or 3-element slice.
- `builder.rs` instance output `if self.err.is_some() { return }` after a
  failed `wide_net` allocation: the instance's net budget is pre-checked.
- `datapath/seq.rs` `writes.first()` else-arm in `regfile`: the write-port
  count is validated against the config earlier, so the slice is non-empty.

| Independently publishable: narrow public API, no chip-specific code, `hardware-vm` only a dev-dependency | pass |
| VER31 F8: zero third-party runtime dependencies | **pending (transitive)**: `gate-netlist-format` depends on `serde`/`serde_json`; this crate adds none |
| Warrant assurance profile / evidence harness (as in `logic-gates`) | **pending**: not generated for this crate; the bound rows above close with Warrant W1/W2 |
| Per-operation seccomp/Landlock runtime-capability gate (VER08b) | **pending**: not wired for this crate |

## Testing

```text
cargo test -p hnl-builder                      # everything
cargo run -p hnl-builder --example cell_counts # the table above
```
