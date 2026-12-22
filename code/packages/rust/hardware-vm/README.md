# hardware-vm

Event-driven combinational simulation kernel for the silicon-stack HIR.

## What it does

`hardware-vm` evaluates **continuous assignments** (`ContAssign`) reactively: when
an input changes, the VM re-evaluates every assignment sensitive to that signal and
cascades until quiescence.  This models the behaviour of purely combinational RTL
(wires, assigns, no clocked registers).

### Conceptual model

```
assign sum = a + b
```

1. Build a **sensitivity map**: which signals appear on each `ContAssign` RHS?
2. At t=0, evaluate every assignment once (bootstrap).
3. On `set_input("a", 3)`: update `a`, look up all assignments sensitive to `a`,
   re-evaluate them (updating `sum`), and cascade any further changes.

## Where it fits

```
hdl-ir → hardware-vm → vcd-writer
                    → subscriber callbacks (coverage, assertion, ...)
```

`hardware-vm` sits between the HIR structural description and observable waveforms.

## Usage

```rust
use hardware_vm::HardwareVm;
use hdl_ir::Hir;

let hir = Hir::from_json(json_str).unwrap();
let mut vm = HardwareVm::new(hir).unwrap();

// Drive inputs.
vm.set_input("a", 3).unwrap();
vm.set_input("b", 5).unwrap();

// Read any signal (input or output).
assert_eq!(vm.read("sum"), 8);

// Subscribe to all value-change events.
vm.subscribe(|ev| println!("t={} {} = {}", ev.time, ev.signal, ev.new_value));

// Force / release for debug override.
vm.force("sum", 99);
vm.release("sum"); // reverts to combinational value
```

## API

| Method | Description |
|--------|-------------|
| `new(hir)` | Build VM from an HIR document; bootstraps all assigns at t=0 |
| `set_input(name, val)` | Drive an `In` or `Inout` port; cascades reactive updates |
| `read(name)` | Read current value of any signal |
| `force(name, val)` | Override a signal (ignores normal drivers) |
| `release(name)` | Remove force; normal drivers resume |
| `subscribe(cb)` | Register a `Fn(&Event)` called on every value change |
| `stats()` | Return event count, cont-assign run count, final time |

## Supported expression types

`Lit`, `NetRef`, `VarRef`, `PortRef`, `Slice`, `Concat`, `Replication`,
`Unary`, `Binary`, `Ternary`.  `FunCall`, `SystemCall`, and `Attr` return 0
(v0.2.0 work item).

## HNL simulator (`hardware_vm::hnl`)

A cycle-accurate simulator for gate-level `gate_netlist_format::Netlist`s with
flip-flops.  Hierarchical netlists are flattened, then validated (single driver,
driven inputs, no combinational loops).

```rust
use hardware_vm::hnl::{HnlSimulator, HnlSimulator64};

let mut sim = HnlSimulator::new(&netlist)?;   // counter with ports clk, rst, q[4]
sim.tick("clk")?;                              // low -> high (edge) -> low
assert_eq!(sim.read("q")?, 1);
sim.set_input("rst", 1)?;                      // async reset: q == 0 immediately
assert_eq!(sim.read("q")?, 0);

// 64 independent simulations in one pass (bit k of every word = lane k).
let mut wide = HnlSimulator64::new(&netlist)?;
wide.set_input_lanes("rst", &[0b1010])?;       // reset lanes 1 and 3 only
wide.tick("clk")?;
let q_lane_0 = wide.read_lane("q", 0)?;
```

* Cells: all combinational builtins, `CONST_0/1`, `DFF`, `DFF_R`, `DFF_S`, `DFF_RS`.
  `DLATCH`, `TBUF` and `INOUT` ports are rejected.
* Flops sample on the rising edge with a two-phase update; async active-high
  `R`/`S` with priority R > S > D; power-up value 0.  A write that changes data
  bits and raises a clock in the same port applies the data first, then the
  edge (HNLF s1.5).
* Every flop's `CLK` must be wired directly to a top-level input port
  (derived/gated clocks are rejected with `HnlError::DerivedClock`).
* State access: `flop_names()`, `state()`, `load_state()` (and `load_state_named()`);
  an asserted async `R` (or `S`) overrides the loaded value (R beats S).
* **State-independent asynchronous controls** (HNLF s1.4, VER18 s3.5): every
  `R` and `S` pin must be a function of constants and non-clock primary inputs
  only (a `NOT rst_n` cell is fine, `R = Q_other` is not).  Anything else is
  rejected by `new` with `HnlError::Unsupported`.  With this rule the
  effective state is `q_eff = R ? 0 : S ? 1 : Q`, `settle` is one pass, and a
  flop held in reset never exposes `D` (at an edge) or a loaded value (in
  `load_state`), even transiently.  This *narrows* what the first 0.2.0 draft
  accepted: designs whose R/S read flop state used to be iterated to a fixed
  point, which made the result depend on instance order (a transient value
  could latch in a sticky set/reset) and let a long chain cost `flops x cells`.
* Construction also rejects: duplicate flip-flop instance names (so
  `load_state_named` is unambiguous), a net named like a port (it would shadow
  the port), and any `validate()` *warning* (an undriven output would
  silently read 0).
* After a panic unwinds out of an update (only possible with a custom `Lane`),
  the simulator is `HnlError::Poisoned`: every later call fails until `reset()`
  (power-up state) or a successful `load_state()`.
* Levelized evaluation: combinational cells are topologically sorted once.

Benchmark (release build, 1,000 cells = 250 x DFF/XOR2/AND2/NOT, 10,000
ticks; `cargo test --release -p hardware-vm --test test_hnl -- --ignored --nocapture`):
scalar ~54 ms (~184k cycles/s); 64-lane ~56 ms (~11.4M lane-cycles/s).

## Resource budgets and error text (HNL)

The simulator takes untrusted netlists and untrusted names and values.  On
top of the `gate-netlist-format` limits (`MAX_FLAT_BITS` 1M, `MAX_FLAT_CELLS`
100k, `MAX_WIDTH` 4 096, `MAX_HIER_DEPTH` 64, names <= 256 bytes; the format
tightened these to about 10x what any planned chip needs) it adds:

| Constant | Value | Meaning |
|---|---|---|
| `hnl::MAX_ERROR_CHARS` | 512 | longest `Display` of an `HnlError` (the cap applies to the escaped output); every character outside printable ASCII is shown as `\u{..}` |

There is no settle budget any more: asynchronous controls are state
independent, so `settle` is exactly one pass over the logic (plus one more
only if an async flop changed), O(cells + flops).  `HnlError::LimitExceeded`
is kept as a reserved variant nothing returns.  `HnlSimulatorG::work()` is a
deterministic cost counter that tests use to assert operation counts instead
of wall time.

Measured at the format's maximum, in a release build. The ignored scale test
builds a 100 000-cell NOT chain, runs it, frees both, and then refuses 100 001
cells. The whole test takes 0.97 s with a peak RSS of 182 MB (the first
netlist and simulator are dropped before the second netlist is built, so this
is one netlist plus one simulator). The simulator's own tables (a lane word
per net bit, a few words per cell) add less than the netlist itself.

Per-input-change cost on the worst shape the review found (90 000 DFF_RS flops
with R/S from random input bits, release build): a tick takes about 8 ms
before and after the single-pass change (7 ms and 8 ms in three runs each);
construction about 0.5 s either way (the independence pass is one linear
sweep). The shape that used to be quadratic, an async chain, now fails at
`new` in one linear pass instead of costing about 220 ms per settle (and
failing with `LimitExceeded`) at 50 000 cells.

## Tests

```
cargo test -p hardware-vm                      # everything below, debug build
cargo test --release -p hardware-vm --test hostile_cwe400_770_407_resources -- --ignored   # max-cell scale
HNL_FUZZ_ITERS=20000 cargo test --release -p hardware-vm --test hostile_fuzz               # long fuzz soak
```

137 tests run by default (6 unit, 11 HIR integration, 23 HNL integration, 12
async-control regression, 1 doc-test, 84 hostile/fuzz/G3), plus 2
`#[ignore]`d that `BUILD` and `BUILD_windows` run in release: the HNL benchmark
(with behavioural asserts) and the max-cell (100k) scale test.

| File | Tests | Covers |
|---|---|---|
| `tests/test_hnl.rs` | 23 | functional behaviour of the HNL simulator |
| `tests/test_hnl_async_controls.rs` | 12 | review regressions: the M1 glitch circuit in all four orderings and its mirror, cross-coupled/oscillating controls, clock-derived controls, HNLF s1.5 `q_eff` table row by row (R through a cell), masked `load_state` in both lane modes, duplicate flop names, port/net clash, undriven output, poisoned state |
| `tests/hostile_cwe20_input_validation.rs` | 25 | unknown names, widths and values, derived clocks, DLATCH/TBUF/INOUT, loops, bad bit indices, state-dependent async controls rejected, argument errors never mutate |
| `tests/hostile_cwe400_770_407_resources.rs` | 13 (+1 ignored) | operation-count and scaling-ratio checks (no absolute time bounds), one-pass settle, bit/cell/width limits, max-cell scale |
| `tests/hostile_cwe674_recursion.rs` | 7 | 100k-300k-deep chains on a 256 KiB stack, hierarchy depth |
| `tests/hostile_cwe190_704_arithmetic.rs` | 8 | `u64::MAX`/`usize::MAX`/`u32::MAX` lanes, widths, values, bits |
| `tests/hostile_injection_encoding_misc.rs` | 21 | hostile names, error escaping, no-`unsafe`, thread safety |
| `tests/hostile_fuzz.rs` | 6 | seeded fuzz, reference model, 64-lane differential, struct and JSON mutation |
| `tests/test_integration.rs` | 4 | G3: JSON -> `from_json` -> `validate` -> `HnlSimulator` -> run |

## Quality gates

Gate ladder from ING00 section 9.  Status is `pass` (with the number or
command) or `PENDING` (with what is missing).

| Gate | Status |
|---|---|
| G1 line coverage >= 95% on `src/hnl.rs` | pass: 96.09% (562 lines, 22 missed; see below) |
| G1 branch coverage >= 95% on `src/hnl.rs` | pass: 96.67% (90 branches, 3 missed) as reported by `llvm-cov report` |
| G2 hostile-input and fuzz tests | pass: `tests/hostile_*.rs` (one group per applicable weakness class); seeded fuzz with a reference model, a 64-lane-equals-64-scalar differential and struct/JSON mutation; `HNL_FUZZ_ITERS` for long soaks |
| G-sec `#![forbid(unsafe_code)]` | pass: no unsafe code in the crate |
| G-sec `required_capabilities.json` (`capabilities: []`) | pass |
| G-sec analyzer `--dir .`, `--check-module`, `--verify-cert effect_certificate.json` (in `BUILD` and `BUILD_windows`) | pass |
| G-sec weakness matrix, no open row | pass for the matrix below; the bounded-heap and bounded-steps *proofs* are PENDING (Warrant W1/W2) |
| G3 integration (JSON -> flatten -> simulate vs an integer model) | pass: `tests/test_integration.rs` |
| clippy `--all-targets -D warnings`, `cargo fmt` | pass |
| G4 (independent oracle: `intel4004-gatelevel`, Verilator), G5 exhaustive, G6 SAT, G7 Warrant | PENDING (later rungs, not attempted here) |
| F8 zero third-party runtime dependencies | PENDING transitively, one dependency left: `gate-netlist-format` no longer uses serde (it is on the in-repo `coding_adventures_bounded_json`), but `hdl-ir` (the HIR the event-driven VM consumes) still depends on serde and serde_json |
| `assurance_report.json` | PENDING: needs a Warrant document for this crate |
| Miri | not applicable: no `unsafe` |

The analyzer prints `PASS: package 'rust/hardware-vm' capability check
succeeded`, `PASS: src/capabilities.rs is up to date` and `PASS: effect
certificate for 'rust/hardware-vm' verified (label: proved, entry_points: 7,
declared_effects: 0)`.  Note the certificate's seven entry points are the HIR
`HardwareVm` methods: the analyzer's entry-point detection does not list the
`hnl` module's public API, but it scans every `src/` file (`hnl.rs` included)
for capabilities and finds none.  The word "proved" there is the analyzer's
own label for "no capability found in the scanned source"; nothing in this
README claims more than the tests show.

### Measuring branch coverage

Tarpaulin cannot measure branch coverage, so the figures come from rustc's LLVM
instrumentation (same recipe as `gate-netlist-format`):

```sh
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch" \
  LLVM_PROFILE_FILE='prof/p-%p-%m.profraw' cargo test -p hardware-vm
llvm-profdata merge -sparse prof/*.profraw -o all.profdata
llvm-cov report --instr-profile=all.profdata --show-branch-summary \
  <every test binary under target/debug/deps as --object> --sources src/hnl.rs
```

(`rustup component add llvm-tools` provides `llvm-profdata` and `llvm-cov`.)
Result for `src/hnl.rs`: lines 96.09% (562, 22 missed), branches 96.67% (90, 3
missed), regions 96.42%, functions 95.38%.

Because `HnlSimulatorG<L>` is generic and every test binary instantiates its
own copy, `llvm-cov report` scores each generic function by its single best
instantiation; the tests are arranged (a multi-clock test, a settle-budget
test and the `levelize` unit tests live where the best instantiation needs
them) so one instantiation reaches every branch.

Genuinely unreachable code, listed with reasons:

* `pin()`'s "empty connection" error (`c.bits.first()` is `None`): `validate()`
  rule R5 rejects a pin connection whose bit count is not the pin width (1), so
  an empty bit list never reaches the simulator.  It stays as a defensive error
  so that relaxing validation cannot turn into an index panic.  The same goes
  for the "duplicate port name" error (`validate()` rejects duplicate ports
  first).
* The remaining missed lines and functions are un-instantiated placeholder
  copies of the generic functions that rustc emits for the library's own test
  build (`HnlSimulatorG<_>` closures never called with a concrete lane type).
* `levelize`'s `CombinationalLoop` is unreachable through `HnlSimulator::new`
  (R10 rejects loops first, except in the unreachable-in-practice case that
  R10 is skipped past its 50M-edge cap); it is covered directly by the
  `levelize_*` unit tests in `src/hnl.rs`.

## Weakness matrix

One row per class of the weakness registry v2
(`code/specs/data/weakness-registry-v2.json`, 29 classes).  Status words:
`excluded (analyzer)` means `#![forbid(unsafe_code)]` plus the capability
analyzer make the class inexpressible (the crate has no `unsafe`, no
capability, no filesystem, process, environment, clock or randomness use);
`attacked: tested` means a test runs the attack and pins the observed result (a
clean `Err` or a documented result); `not applicable` carries its reason;
`pending` names what closes it.  **Nothing here is claimed as proved**: every
`attacked: tested` row is evidence from tests, not a proof.  Bounded-heap and
bounded-steps *proofs* are pending the Warrant track (W1/W2).  Test names are
`file::test`; `*` is a prefix.

| CWE | Class | Status | Attack test | What closes it |
|---|---|---|---|---|
| 416 | Use After Free | excluded (analyzer) | `hostile_injection_encoding_misc::cwe476_415_416_787_125_the_crate_contains_no_unsafe_code`; `hostile_fuzz::*` | `#![forbid(unsafe_code)]` (compiler) + analyzer `unsafe_code=absent` |
| 787 | Out-of-bounds Write | excluded (analyzer) | `hostile_injection_encoding_misc::cwe125_787_every_public_index_taking_entry_point_rejects_out_of_range_input`; `hostile_cwe20_input_validation::cwe20_bit_indices_past_the_end_of_a_net_never_alias_or_panic`; `hostile_fuzz::*` | safe Rust bounds checks; bit indices validated by `gate-netlist-format` (R5/R9) before use |
| 125 | Out-of-bounds Read | excluded (analyzer) | same as 787; `hostile_cwe190_704_arithmetic::cwe190_lane_indices_at_and_beyond_the_limits` | as 787 |
| 415 | Double Free | excluded (analyzer) | `cwe476_415_416_787_125_*` (as 416) | `forbid(unsafe_code)`: ownership is compiler-enforced |
| 476 | NULL Pointer Dereference | excluded (analyzer) | `cwe476_415_416_787_125_*` (as 416); `hostile_fuzz::*` | non-nullable references, no raw pointers |
| 190 | Integer Overflow to Buffer Boundary | attacked: tested (the memory-corruption outcome is also excluded (analyzer)) | `hostile_cwe190_704_arithmetic::cwe190_*` | checked shifts (`Lane::lane` guards `k >= 64`), explicit `width == 64` branch, format limits keep `offset + bit` tiny |
| 78 | OS Command Injection | excluded (analyzer: no process capability) | `hostile_injection_encoding_misc::cwe78_89_22_94_1321_hostile_names_are_just_keys` | analyzer: no `proc` capability |
| 89 | SQL Injection | not applicable: no database or query code | same probe as 78 (`x'; DROP TABLE nets; --` is an ordinary name) | n/a |
| 22 | Path Traversal | excluded (analyzer: no filesystem capability) | `hostile_injection_encoding_misc::cwe22_a_filename_is_not_a_document`; probe in `cwe78_89_22_94_1321_*` (`../../etc/passwd`) | analyzer: no `fs` capability |
| 79 | Cross-Site Scripting | not applicable: no HTML output; OBSERVED that error text is not HTML-escaped | `hostile_injection_encoding_misc::cwe79_error_text_is_not_html_but_is_also_not_html_escaped` | callers embedding messages in HTML must escape them |
| 94 | Code Injection / Eval | not applicable: nothing is evaluated; names and parameters are inert data | `hostile_injection_encoding_misc::cwe94_1321_843_json_pipeline_treats_every_field_as_data` | n/a (compiled, no eval) |
| 116 | Improper Output Encoding | attacked: tested | `hostile_injection_encoding_misc::cwe116_display_escaping_leaves_printable_ascii_unchanged`; `cwe117_*` | `sanitize()` over every `Display`: every character outside printable ASCII is escaped |
| 117 | Log Injection | attacked: tested (found and fixed: `Display` used raw names in `{name}` positions and `DerivedClock`/`Unsupported`/`Invalid` text; now every message is escaped and capped) | `hostile_injection_encoding_misc::cwe117_display_of_every_variant_is_free_of_raw_control_characters`; `cwe117_exact_escaping_of_a_forged_log_line`; `cwe117_errors_raised_by_hostile_netlists_are_escaped_too`; `cwe117_overlong_messages_are_truncated_with_an_ellipsis`; `cwe117_every_non_printable_ascii_character_is_escaped` (U+2028/2029, U+061C, U+2060, U+00AD, U+FFF9, tag characters, DEL, C1); `cwe117_the_cap_applies_to_the_escaped_output` (2,000 controls stay within 512 displayed characters) | `sanitize()` + `MAX_ERROR_CHARS`; accessors such as `flop_names()` still return raw names (OBSERVED) |
| 400 | Uncontrolled Resource Consumption | attacked: tested; pending: Warrant W1/W2 bounded-heap and steps proof (found and fixed: `settle` was `passes x cells`; first bounded by a work budget, now removed by rejecting state-dependent R/S, so `settle` is one pass) | `hostile_cwe400_770_407_resources::cwe400_*`; `hostile_cwe20_input_validation::cwe20_cwe400_a_long_async_chain_is_rejected_not_iterated` | state-independent R/S rule (checked in `new`); Warrant W1/W2 |
| 409 | Decompression Bomb | not applicable: nothing is decompressed (declared-size amplification is CWE-400/770) | `hostile_injection_encoding_misc::cwe409_no_decompression_and_a_bomb_shaped_document_is_bounded` | n/a |
| 674 | Uncontrolled Recursion | attacked: tested; pending: Warrant proof | `hostile_cwe674_recursion::*` (chains of `MAX_FLAT_CELLS` and `MAX_FLAT_CELLS - 1` gates on a 256 KiB stack; hierarchy at and past the depth limit, also on 256 KiB) | iterative Kahn levelization; the format's flatten is iterative and stops at `MAX_HIER_DEPTH`; Warrant proof pending |
| 1333 | ReDoS | not applicable: no regular expressions | `hostile_injection_encoding_misc::cwe1333_regex_shaped_names_cost_nothing_special` | n/a |
| 407 | Inefficient Algorithmic Complexity | attacked: tested; pending: Warrant W1/W2 steps proof (found and fixed: per-flop clock check was O(flops x signals); `load_state_named` was O(names x flops)) | `hostile_cwe400_770_407_resources::cwe407_*` | precomputed input-bit table, flop-name index; steps proof pending |
| 208 | Observable Timing Discrepancy | not applicable: no secrets are handled | (blank: no secret-dependent operation exists to attack) | n/a |
| 330 | Insufficiently Random Values | not applicable: no randomness used | (blank: the library draws no random values; the fuzz tests use a seeded splitmix64 only in test code) | n/a |
| 327 | Broken or Risky Crypto | not applicable: no cryptography | (blank: no cryptographic code) | n/a |
| 326 | Inadequate Encryption Strength | not applicable: no cryptography | (blank: no cryptographic code) | n/a |
| 362 | Race Condition | attacked: tested (no shared mutable state; `Send + Sync` plain data) | `hostile_injection_encoding_misc::cwe362_*` | `forbid(unsafe_code)`; no interior mutability |
| 367 | TOCTOU | not applicable: no filesystem; the simulator owns a copy and caches no check | `hostile_injection_encoding_misc::cwe367_the_simulator_owns_a_copy_and_caches_no_check_across_calls` | n/a |
| 502 | Deserialization of Untrusted Data | attacked: tested (the simulator deserializes nothing; the document goes through `Netlist::from_json`, covered in `gate-netlist-format`) | `hostile_injection_encoding_misc::cwe843_wrong_json_types_never_reach_the_simulator`; `hostile_fuzz::fuzz_mutated_json_*` | typed decoder in `gate-netlist-format` |
| 1321 | Prototype Pollution | not applicable: Rust, typed structs | `hostile_injection_encoding_misc::cwe94_1321_843_json_pipeline_treats_every_field_as_data` (`__proto__`, `constructor` are ordinary names) | n/a |
| 20 | Improper Input Validation | attacked: tested | `hostile_cwe20_input_validation::*`; `hostile_fuzz::*` | validation in `new` (flatten + validate + clock/cell checks) and in every `set_input*`/`load_state*`/`read*` |
| 843 | Type Confusion | attacked: tested | `hostile_injection_encoding_misc::cwe843_wrong_json_types_never_reach_the_simulator`; `hostile_cwe190_704_arithmetic::cwe704_lane_trait_methods_are_total_over_usize` | static typing, no escape hatch (analyzer) |
| 704 | Incorrect Type Conversion or Cast | attacked: tested (found and fixed: `Lane::lane(k)` shifted by an unchecked `k`: panic in debug, wrong lane if truncated) | `hostile_cwe190_704_arithmetic::cwe704_*`; `cwe190_*` | `k < 64` guard; no narrowing casts on caller values |

## Audit of input-dependent loops and allocations in `src/hnl.rs`

Every loop and allocation whose size depends on the netlist or the caller, with
what bounds it and the test that exercises it.  "Format caps" means the
`gate-netlist-format` limits in the table above (`flatten()` enforces them
before the simulator runs).

| Location (function) | Size depends on | Bound | Test |
|---|---|---|---|
| `sanitize` loop | error text length | stops reading once the escaped output exceeds `MAX_ERROR_CHARS`, so a 5 MB name costs only a prefix | `cwe770_error_values_do_not_grow_the_message_unboundedly`, `cwe117_the_cap_applies_to_the_escaped_output` |
| `new`: ports and nets loops, `sigs` map, `vals` (`vec![ZERO; total]`), `is_input_bit`, `is_clock` | declared bits and names | format caps: `MAX_FLAT_BITS` (1M bits), names <= 256 bytes; one lane word (1 or 8 bytes) per bit | `cwe770_at_the_bit_budget_the_lane_words_are_the_only_big_allocation`, `cwe770_over_the_bit_budget_*` |
| `new`: `is_input_bit` fill | port widths | sum of port widths <= declared bits | same |
| `new`: instance loop, `comb`/`flops` vectors, `pin()` lookups | cells | `MAX_FLAT_CELLS` (100k); O(1) map lookups per pin | `cwe770_cell_count_limit_is_the_formats`, `cwe400_770_the_largest_accepted_netlist_builds_and_runs` (ignored, release) |
| `new`: per-flop clock check | flops | O(1) table lookup (was O(signals) per flop) | `cwe407_clock_check_is_linear_in_flops_times_signals_free` |
| `new`: `flop_index` (also the duplicate-name check) | flops | O(flops) one-time | `cwe407_load_state_named_is_linear_in_flops_plus_names`, `l2_duplicate_flop_names_are_rejected` |
| `new`: state-independence pass over `comb` and flop R/S pins | cells + flops | one linear sweep in levelized order | `m1_*`, `cwe400_async_chain_is_rejected_in_one_pass_not_iterated` |
| `levelize`: `driver`, `indeg`, `fanout`, `ready`, `order` | bits, cells, edges (<= 4 per cell) | iterative Kahn, O(cells + edges); no recursion | `cwe674_longest_accepted_chain_does_not_touch_the_stack`, `cwe407_levelization_is_linear_for_wide_fanout_and_diamonds` |
| `settle`: one `eval_comb`, one loop over `async_flops`, at most one more `eval_comb` | cells + async flops | exactly one pass, no iteration | `cwe400_many_async_flops_settle_with_exactly_one_pass`, `cwe400_settle_cost_is_a_single_pass_when_nothing_is_asynchronous` |
| `eval_comb` loop | cells | one pass over `comb` | same |
| `set_input_lanes`: `Sig` clone, `updates` vector, flop loop, `range` zip | port width (<= 4 096); flops | width checked against `lanes.len()` first; `updates` <= flops | `cwe770_widest_legal_port_runs_in_both_lane_modes`, `cwe20_wrong_lane_vector_lengths_are_rejected` |
| `set_input`: `lanes` vector | port width, only if <= 64 | `WidthTooLarge` past 64, before allocating | `cwe20_wide_ports_cannot_be_used_as_u64` |
| `state`, `flop_names`, `load_state` loops | flops | O(flops); `load_state` length must equal flops | `cwe20_state_vectors_of_the_wrong_length_are_rejected` |
| `load_state_named`: `staged` copy, loop over caller pairs | flops + caller list | O(flops + pairs) with the name index; the caller's own list length | `cwe407_load_state_named_is_linear_in_flops_plus_names`, `observed_load_state_named_with_repeated_names_is_last_write_wins` |
| `read_lanes`: `to_vec` | port width | <= `MAX_WIDTH` | `cwe770_widest_legal_port_runs_in_both_lane_modes` |
| `read_lane`: bit loop | port width | <= 64 (`WidthTooLarge` otherwise) | `cwe20_wide_ports_cannot_be_used_as_u64` |
| `Clone` of the simulator | whole state | linear copy | `cwe674_cloning_and_dropping_a_deep_simulator_is_not_recursive` |

## `OBSERVED:` behaviours

Surprising but harmless; each is pinned by a test so a change is deliberate.

1. `hostile_cwe20_input_validation::a_rejected_argument_never_changes_the_simulator`
   (replaces the old "after `Unstable` the inputs stay applied"): `Unstable`
   no longer exists, and every argument error is detected before anything is
   written, so a failed call leaves the simulator unchanged.  The only way to
   leave it half-updated is a panic unwinding out of a custom `Lane`; that
   poisons the simulator (`test_hnl_async_controls::l6_*`).
2. `hostile_cwe400_770_407_resources::observed_load_state_named_with_repeated_names_is_last_write_wins`:
   naming a flop twice is accepted; the later pair wins, and cost is linear in
   the list sent.
3. `hostile_cwe674_recursion::observed_the_depth_cap_now_binds_before_the_name_cap`:
   flattened names are `_`-joined. At the old depth limit (256), one-letter
   instance chains hit the 256-byte name limit near depth 128. At
   `MAX_HIER_DEPTH` = 64 the longest flat name is about 130 bytes, so the
   deepest accepted hierarchy builds, and depth 65 is refused by the depth
   check. (The format's flatten used to recurse and overflowed a 256 KiB debug
   stack at depth 256; it is now iterative.)
4. `hostile_injection_encoding_misc::observed_debug_formatting_of_errors_escapes_controls_but_names_are_raw_data`:
   `flop_names()` and other accessors return names verbatim; only error text is
   escaped.
5. `hostile_injection_encoding_misc::cwe79_error_text_is_not_html_but_is_also_not_html_escaped`:
   `<script>` stays literal in messages.
6. `Lane::lane(k)` for `k >= LANES` returns `false` (documented on the trait);
   `read_lane` rejects such a lane with `BadLane` first.
7. Semantic narrowing: a design whose R or S depends on a flop output or a
   clock is rejected at construction (`Unsupported`), where the first 0.2.0
   draft accepted and iterated it.  See `hostile_cwe20_input_validation::cwe20_async_feedback_through_flop_state_is_rejected_at_construction`.
8. `HnlSimulatorG::work()` is a public counter (cell evaluations, async-flop
   updates and edge-sampled flops); it exists so tests assert operation counts
   and is not part of the simulation semantics.
