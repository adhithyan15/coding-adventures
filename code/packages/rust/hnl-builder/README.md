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
* **Caps** (`Limits`; width, cells and modules equal the `gate-netlist-format`
  constants `MAX_WIDTH`, `MAX_FLAT_CELLS`, `MAX_MODULES`; net bits are
  deliberately tighter than the format): width 4 096, flattened cells
  100 000, **net bits** per module 250 000 (`max_nets` counts bits, not nets;
  about 10x the largest planned chip and 2.5x the cell cap, so a design at
  the cell cap with one output bit per cell still fits; the format allows
  1 000 000 and a caller may raise `max_nets` that far, which costs about
  300 MB and 1.2 s at `finish()`, mostly the format's `validate()`, above the
  256 MB the defaults stay under), net bits over all modules 4 000 000 (`MAX_TOTAL_BITS`),
  instance pin bits per module 5 000 000 (`MAX_FLAT_WORK`), modules 4 096,
  module nesting 32, name length 128 bytes; decoder select <= 16 bits,
  register-file ports <= 256.  A caller who raises a limit is clamped to the
  format's hard ceilings (`HARD_MAX_*`, nesting <= `MAX_HIER_DEPTH`, names <=
  `MAX_NAME_LEN`, modules <= `MAX_MODULES`).  Every cap is checked **before**
  the allocation or loop it bounds; size products use
  `checked_mul`/`checked_add`.
* **Amplification is counted, not expanded**: every cell the finished netlist
  will contain is charged when the call that causes it is made, including the
  ones `finish()` adds later: one BUF per `drive_output` bit, one BUF and one
  net bit per bit of a bus gathered from several nets, and an instance costs
  at least one cell (or the flattened size of its module, if larger), so
  millions of empty instances, a 1 -> 200 000 output fan-out, or "two
  instances of the previous module" repeated 30 times are refused at the
  limit instead of producing a netlist that `flatten()` cannot digest.
  Instance output bits are charged against the net-bit budgets before the
  nets are allocated, and the total-bit budget travels through every nested
  `define_module`, so child modules cannot each take a fresh budget.
* **Signals carry their builder's identity.**  A `Sig` from another builder
  (or from the parent builder, inside a `define_module` closure) is rejected
  with `ForeignSignal` even when its net number is in range; `placeholder()`
  is an invalid sentinel that no check accepts.  Replacing the child builder
  inside a closure is detected after the closure returns.
* **Module names** may not be the top name, an enclosing module being defined,
  an existing module, or a built-in cell type (`BUF`, `AND2`, ...).
* **`finish()` fails closed**: it runs `gate_netlist_format`'s `validate()` on
  the result and returns `BuildError::Invalid` (message escaped, at most 200
  characters) if it reports anything, so every `Ok(Netlist)` is a valid HNL
  netlist (single driver per net, no cell driving an input port, ...).
* **Names** match `[A-Za-z_][A-Za-z0-9_]*` and every name the builder emits,
  composed ones (`{hint}_{n}`, `u_{net}`, gather nets) included, is at most
  `max_name_len` (<= 256) bytes; nothing else is ever emitted.
* `#![forbid(unsafe_code)]`; no capabilities (`required_capabilities.json`);
  the committed `effect_certificate.json` is re-verified by every build.

Analyzer output (`coding_adventures_ca_capability_analyzer`):

```text
PASS: package 'rust/hnl-builder' capability check succeeded (7 files scanned, 100 KB)
  WARN: dependency 'gate-netlist-format' is not analyzed by this tool (VER08a G-1)
SUMMARY unsafe_code=absent inline_assembly=absent foreign_linkage=absent ffi=absent unanalyzed_dependencies=1
PASS: src/capabilities.rs is up to date
PASS: effect certificate for 'rust/hnl-builder' verified (label: proved, entry_points: 0, declared_effects: 0)
```

### Worst case at the limits

`cargo run --release -p hnl-builder --example worst_case -- all` runs each
shape in its own process and prints wall time and the process high-water mark
(`VmHWM`).  `tests/hostile_release.rs` asserts <= 2 s and <= 256 MB per shape
with the **default** limits (one shape, raised limits, is separate: see
below).  Measured on the CI-class container:

| shape | verdict | seconds | peak KiB |
|---|---|---|---|
| 249 000 one-bit wires (net-bit cap) | accepted | 0.21 | 76 000 |
| 99 990 chained NOT cells (cell cap) | accepted | 0.38 | 114 000 |
| register file 512 x 32, 2 read ports | accepted | 0.38 | 117 000 |
| 61 input ports of 4 096 bits | accepted | 0.004 | 7 000 |
| 4 095 modules | accepted | 0.03 | 13 000 |
| instance with 99 000 / 150 000 ports | accepted | 0.29 / 0.63 | 65 000 / 111 000 |
| 5 000 inputs with 100-byte names | accepted | 0.009 | 6 000 |
| 1 -> 200 000 output fan-out | refused (cells) | 0.09 | 27 000 |
| 2 000 000 empty instances | refused (cells) | 0.07 | 22 000 |
| 300 instances fed by 4 096 one-bit nets | refused (cells) | 0.002 | 5 000 |
| 100 000 instances with 245 760-bit outputs | refused (net bits) | 0.006 | 8 000 |
| 30 levels of two-instance doubling | refused (cells) | 0.000 | 3 000 |
| 20 modules of 245 760 bits | refused (total bits) | 0.002 | 3 000 |

**Raised limits.**  With `max_nets` raised to the format ceiling
(`HARD_MAX_NETS`, 1 000 000), 999 000 one-bit wires are accepted in 1.2 s with
a peak of 294 000 KiB (about 290 MB): the builder itself needs about 65 MB and
the remaining ~230 MB is `Netlist::validate()` in `gate-netlist-format`, which
`finish()` runs so that an `Ok` netlist is always valid.  That is above the
256 MB envelope, so it is a caller's opt-in, not a default;
`hostile_release::raised_to_ceiling_wires_stay_under_the_documented_figure`
pins it (<= 320 MB, <= 2.5 s).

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
| 416 | Use After Free | excluded (analyzer: `unsafe_code=absent`) | `hostile_fuzz::abandoned_midway_builders_drop_cleanly`, `hostile_review::medium5_swapped_signals_are_rejected_not_just_survived` (a handle from another builder is *rejected*, `ForeignSignal`) |
| 787 | Out-of-bounds Write | excluded (analyzer); bounds-checked indexing, no unsafe | `hostile_arith::indexing_is_never_out_of_bounds_after_a_failure`, `hostile_fuzz::random_call_sequences_never_panic` |
| 125 | Out-of-bounds Read | excluded (analyzer); bounds-checked indexing, no unsafe; an in-range handle of another builder is rejected, not read | same as 787, `hostile_input::unknown_nets_ports_modules_and_foreign_signals`, `hostile_review::medium5_in_range_foreign_signal_is_rejected`, `hostile_review::medium5_parent_signal_inside_a_child_is_rejected`, `hostile_review::medium5_placeholder_is_never_a_valid_input` |
| 415 | Double Free | excluded (analyzer) | `hostile_fuzz::abandoned_midway_builders_drop_cleanly` |
| 476 | NULL Pointer Dereference | excluded (analyzer); no raw pointers, lookups return `Option` | `hostile_input::unknown_nets_ports_modules_and_foreign_signals` |
| 190 | Integer Overflow to Buffer Boundary | attacked: tested; pending: Warrant W1/W2 proof that every size computation is checked | `hostile_arith::product_overflow_paths_are_checked`, `hostile_arith::every_block_rejects_huge_parameters_cleanly`, `hostile_arith::mux_tree_cell_count_at_the_boundary` |
| 78 | OS Command Injection | excluded (analyzer: no `proc` capability) | `hostile_input::hostile_names_are_rejected_everywhere_a_name_is_taken` (`$(reboot)`, backticks, `;`) |
| 89 | SQL Injection | not applicable: no SQL engine or query construction | same test (`' OR '1'='1`) |
| 22 | Path Traversal | excluded (analyzer: no `fs` capability) | same test (`../etc/passwd`, `..\windows`) |
| 79 | Cross-Site Scripting | not applicable: no HTML/DOM output | same test (`<script>`) |
| 94 | Code Injection / Eval | excluded (analyzer: compiled, no dynamic eval) | same test (`{{7*7}}`, `__import__('os')`) |
| 116 | Improper Output Encoding | attacked: tested (names restricted to `[A-Za-z0-9_]` and bounded by `max_name_len` *including composed names*; JSON written by serde) | `hostile_input::observed_accepted_names_are_emitted_verbatim_and_stay_data`, `hostile_review::l1_composed_names_obey_max_name_len`, `hostile_review::l1_cell_names_obey_max_name_len`, `hostile_review::l1_gather_net_names_obey_the_format_limit` |
| 117 | Log Injection | excluded (analyzer: no logging capability); error text is escaped and clipped | `hostile_input::observed_error_text_escapes_and_clips_hostile_names` |
| 400 | Uncontrolled Resource Consumption | attacked: tested (cells, net bits, total bits, pins all charged *before* the work); pending: Warrant W1/W2 linear step bound | `hostile_resource::cell_cap_stops_work_at_the_limit`, `hostile_resource::huge_blocks_hit_the_documented_cap_before_building_anything`, `hostile_resource::inert_builder_allocates_nothing_more`, `hostile_resource::net_cap_stops_wire_allocation`, `hostile_review::high2_*`, `hostile_review::high3_*`, `hostile_review::medium4_pin_budget_is_enforced`, release: `hostile_release::*` (every shape within 2 s) |
| 409 | Decompression Bomb | not applicable: no decompression; its analogue, *amplification* (a small request that expands to a huge netlist), is attacked | `hostile_review::high1_output_bufs_are_charged` (1 -> N outputs), `hostile_review::high1_gather_bufs_are_charged`, `hostile_review::high1_empty_instances_are_charged`, `hostile_review::high1_hierarchy_doubling_is_refused`, `hostile_review::high1_stored_flat_includes_finish_bufs`, `hostile_review::high2_instance_output_bits_are_charged`, `hostile_resource::hierarchy_amplification_is_counted_not_expanded`; release: `hostile_release::refused_shapes_are_refused_inside_the_envelope` |
| 674 | Uncontrolled Recursion | attacked: tested (generators are loops; user recursion cut off by the depth limit); pending: Warrant W1/W2 proof | `hostile_resource::recursive_generators_are_cut_off_by_the_depth_limit`, `hostile_resource::observed_library_generators_are_iterative` |
| 1333 | ReDoS | excluded (analyzer: no regex, no regex dependency); name validation is a plain character loop | `hostile_input::name_length_boundary` (10 MB name rejected by length) |
| 407 | Inefficient Algorithmic Complexity | attacked: tested (counts asserted; the quadratic instance port matching is a single hash lookup per port, and surplus connections are refused before any matching); pending: Warrant W1/W2 complexity bound | `hostile_resource::thousands_of_colliding_names_stay_linear_and_unique`, `hostile_resource::near_duplicate_name_storm_is_deterministic`, `hostile_resource::many_outputs_use_constant_time_lookup`, `hostile_resource::wide_instance_outputs_flatten_without_quadratic_scans`, `hostile_review::medium4_many_ports_instance_is_correct_and_counted`, `hostile_review::medium4_surplus_connections_are_refused_before_any_matching`, `test_names::*`; release: `hostile_release::accepted_shapes_fit_the_envelope` (99 000 / 150 000-port instance: 0.4 / 0.7 s, was 19 s) |
| 208 | Observable Timing Discrepancy | not applicable: no secret operand exists; a netlist builder processes public structure | (blank: no secret to time) |
| 330 | Insufficiently Random Values | excluded (analyzer: no `rand` capability; fully deterministic, seeds are caller-supplied in tests) | `test_builder::building_twice_gives_identical_json` (determinism probe) |
| 327 | Broken/Risky Crypto Algorithm | not applicable: no cryptography | (blank: no cipher or digest exists) |
| 326 | Inadequate Encryption Strength | not applicable: no encryption or keys | (blank: no key parameter exists) |
| 362 | Race Condition | excluded (analyzer: no `thread` capability); all mutation needs `&mut`; the only shared state is an atomic id counter that cannot change any output | `hostile_fuzz::interleaved_builders_with_swapped_signals_never_panic`, `hostile_review::medium5_swapped_signals_are_rejected_not_just_survived` |
| 367 | TOCTOU | not applicable: no fs or process state | (blank: no external resource is checked or used) |
| 502 | Deserialization of Untrusted Data | not applicable to this crate (it produces netlists, never reads them); the reader in `gate-netlist-format` is probed | `hostile_input::observed_hostile_json_documents_never_panic_the_reader` |
| 1321 | Prototype Pollution | not applicable: Rust has no prototype chain | (blank: language has no such construct) |
| 20 | Improper Input Validation | attacked: tested (every size, name, shape and signal parameter is validated and rejected with `Err`; module names may not shadow built-in cells or enclosing modules; the result is validated by the format) | `hostile_input::*` (all), `hostile_arith::input_wires_and_konst_bus_across_the_size_ladder`, `hostile_fuzz::*`, `hostile_review::medium6_*`, `hostile_review::medium7_module_named_like_a_builtin_is_refused`, `hostile_review::l3_replacing_the_child_builder_is_detected`, `hostile_review::finish_rejects_a_cell_driving_an_input_port`, `hostile_review::finish_rejects_two_drivers_on_one_wire` |
| 843 | Type Confusion | excluded (analyzer: no unsafe, no transmute, no dynamic dispatch); bit vs bus width confusion probed | `hostile_arith::type_confusion_probe_buses_and_bits_are_distinct_types` |
| 704 | Incorrect Type Conversion or Cast | attacked: tested (`usize->u32` index casts guarded by hard ceilings; no `u64` shift past 63; every limit clamped to the format constant); pending: Warrant W1/W2 proof | `hostile_arith::shifts_and_conversions_near_the_edges`, `hostile_resource::hard_ceilings_clamp_limits_a_caller_raises`, `hostile_review::l2_limits_are_clamped_to_the_format_constants`, `hostile_review::l2_depth_clamp_is_effective`, `hostile_review::high3_module_count_is_clamped_to_the_format_limit` |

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
| Hostile-input attack tests, one group per class, debug and release; full-size shapes (release only) within 2 s and 256 MB each (with the default limits; the raised-to-ceiling 1M-wire shape is pinned separately at <= 320 MB) | pass (`hostile_*`, `examples/worst_case.rs`) |
| Integration: builder -> `flatten()` -> `validate()` -> JSON round trip -> `hardware_vm::hnl` simulation | pass (`test_integration`) |
| Line coverage >= 95% (tarpaulin LLVM, as in BUILD; also measured by the instrumented run below) | pass |
| Branch coverage >= 95% (rustc LLVM instrumentation) | pass: **96.3%** (341/354 branches), line **98.8%** (1615/1635), over `src/` excluding the generated `capabilities.rs`; command below |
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

Result: branches 354, missed 13 (96.3%); lines 1635, missed 20 (98.8%).
`tests/test_branches.rs`, `tests/test_names.rs` and `tests/hostile_review.rs`
exist to reach defensive paths and the review findings (budget exhaustion at
each allocation site, poisoned-builder refusal, module re-definition,
name-collision probing).

The branches still not taken are all defensive guards that no caller input
reaches (not every one is re-proved here; each has a nearby check that makes
it dead today):

- `next_id`: the id counter wrapping to 0 (needs 2^32 builders).
- `charge_bits` entered with an error already recorded: its callers check
  first.
- `fresh_net_name`/`fresh_cell_name`: loop exits that re-check a name already
  proved unique.
- the `_ => DUMMY` arm of the XOR-reduction `chunks(2)` match and the
  `_ => Vec::new()` arm of the mux-tree `chunks(2)` match: `chunks(2)` never
  yields an empty slice or one of three.
- `define_module`: `ModuleExists` after the closure ran (the name was
  checked, and enclosing names are rejected, before it started).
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
