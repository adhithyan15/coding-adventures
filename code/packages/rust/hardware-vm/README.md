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
  `R`/`S` with priority R > S > D; power-up value 0.
* Every flop's `CLK` must be wired directly to a top-level input port
  (derived/gated clocks are rejected with `HnlError::DerivedClock`).
* State access: `flop_names()`, `state()`, `load_state()` (and `load_state_named()`);
  an asserted async `R` (or `S`) overrides the loaded value (R beats S).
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
| `hnl::MAX_SETTLE_WORK` | 50 000 000 | cell evaluations one `settle` may spend; past it `HnlError::LimitExceeded` (async R/S chains otherwise cost `flops x cells`) |
| `hnl::MAX_ERROR_CHARS` | 512 | longest `Display` of an `HnlError`; control and bidi characters are shown as `\u{..}` |

Measured at the format's maximum, in a release build. The ignored scale test
builds a 100 000-cell NOT chain, runs it, and refuses 100 001 cells. The whole
test takes 0.87 s with a peak RSS of 270 MB, which includes building both test
netlists. The simulator's own tables (a lane word per net bit, a few words per
cell) add less than the netlist itself. Earlier, at the old 1M-cell format
limit, construction took about 8 s and peak RSS was about 1.85 GiB.

## Tests

```
cargo test -p hardware-vm                      # everything below, debug build
cargo test --release -p hardware-vm --test hostile_cwe400_770_407_resources -- --ignored   # max-cell scale
HNL_FUZZ_ITERS=20000 cargo test --release -p hardware-vm --test hostile_fuzz               # long fuzz soak
```

123 tests run by default (6 unit, 11 HIR integration, 23 HNL integration, 1
doc-test, 82 hostile/fuzz/G3), plus 2 `#[ignore]`d: the HNL benchmark and the
max-cell (100k) scale test.

| File | Tests | Covers |
|---|---|---|
| `tests/test_hnl.rs` | 23 | functional behaviour of the HNL simulator |
| `tests/hostile_cwe20_input_validation.rs` | 25 | unknown names, widths and values, derived clocks, DLATCH/TBUF/INOUT, loops, bad bit indices, async oscillation |
| `tests/hostile_cwe400_770_407_resources.rs` | 13 (+1 ignored) | linear-time checks, settle budget, bit/cell/width limits, max-cell scale |
| `tests/hostile_cwe674_recursion.rs` | 7 | 100k-300k-deep chains on a 256 KiB stack, hierarchy depth |
| `tests/hostile_cwe190_704_arithmetic.rs` | 8 | `u64::MAX`/`usize::MAX`/`u32::MAX` lanes, widths, values, bits |
| `tests/hostile_injection_encoding_misc.rs` | 19 | hostile names, error escaping, no-`unsafe`, thread safety |
| `tests/hostile_fuzz.rs` | 6 | seeded fuzz, reference model, 64-lane differential, struct and JSON mutation |
| `tests/test_integration.rs` | 4 | G3: JSON -> `from_json` -> `validate` -> `HnlSimulator` -> run |

## Quality gates

Gate ladder from ING00 section 9.  Status is `pass` (with the number or
command) or `PENDING` (with what is missing).

| Gate | Status |
|---|---|
| G1 line coverage >= 95% on `src/hnl.rs` | pass: 98.12% (479 lines, 9 missed; see below) |
| G1 branch coverage >= 95% on `src/hnl.rs` | pass: 100.00% (72 branches, 0 missed) as reported by `llvm-cov report` |
| G2 hostile-input and fuzz tests | pass: `tests/hostile_*.rs` (one group per applicable weakness class); seeded fuzz with a reference model, a 64-lane-equals-64-scalar differential and struct/JSON mutation; `HNL_FUZZ_ITERS` for long soaks |
| G-sec `#![forbid(unsafe_code)]` | pass: no unsafe code in the crate |
| G-sec `required_capabilities.json` (`capabilities: []`) | pass |
| G-sec analyzer `--dir .`, `--check-module`, `--verify-cert effect_certificate.json` (in `BUILD` and `BUILD_windows`) | pass |
| G-sec weakness matrix, no open row | pass for the matrix below; the bounded-heap and bounded-steps *proofs* are PENDING (Warrant W1/W2) |
| G3 integration (JSON -> flatten -> simulate vs an integer model) | pass: `tests/test_integration.rs` |
| clippy `--all-targets -D warnings`, `cargo fmt` | pass |
| G4 (independent oracle: `intel4004-gatelevel`, Verilator), G5 exhaustive, G6 SAT, G7 Warrant | PENDING (later rungs, not attempted here) |
| F8 zero third-party runtime dependencies | PENDING transitively: `gate-netlist-format` depends on serde and serde_json (the analyzer reports `unanalyzed_dependencies=2`) |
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
Result for `src/hnl.rs`: lines 98.12% (479, 9 missed), branches 100.00% (72, 0
missed), regions 96.94%, functions 94.83%.

Because `HnlSimulatorG<L>` is generic and every test binary instantiates its
own copy, `llvm-cov report` scores each generic function by its single best
instantiation; the tests are arranged (a multi-clock test, a settle-budget
test and the `levelize` unit tests live where the best instantiation needs
them) so one instantiation reaches every branch.

Genuinely unreachable code, listed with reasons:

* `pin()`'s "empty connection" error (`c.bits.first()` is `None`): `validate()`
  rule R5 rejects a pin connection whose bit count is not the pin width (1), so
  an empty bit list never reaches the simulator.  It stays as a defensive error
  so that relaxing validation cannot turn into an index panic.  This accounts
  for the 5 missed lines at `hnl.rs:417-421`.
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
| 116 | Improper Output Encoding | attacked: tested | `hostile_injection_encoding_misc::cwe116_display_escaping_leaves_ordinary_text_unchanged`; `cwe117_*` | `sanitize()` over every `Display` |
| 117 | Log Injection | attacked: tested (found and fixed: `Display` used raw names in `{name}` positions and `DerivedClock`/`Unsupported`/`Invalid` text; now every message is escaped and capped) | `hostile_injection_encoding_misc::cwe117_display_of_every_variant_is_free_of_raw_control_characters`; `cwe117_exact_escaping_of_a_forged_log_line`; `cwe117_errors_raised_by_hostile_netlists_are_escaped_too`; `cwe117_overlong_messages_are_truncated_with_an_ellipsis` | `sanitize()` + `MAX_ERROR_CHARS`; accessors such as `flop_names()` still return raw names (OBSERVED) |
| 400 | Uncontrolled Resource Consumption | attacked: tested; pending: Warrant W1/W2 bounded-heap and steps proof (found and fixed: `settle` was `passes x cells`, now `MAX_SETTLE_WORK`) | `hostile_cwe400_770_407_resources::cwe400_*`; `hostile_cwe20_input_validation::cwe20_cwe400_settle_budget_error_is_the_limit_variant_not_unstable` | `MAX_SETTLE_WORK`; Warrant W1/W2 |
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
| `sanitize` loop | error text length | stops at `MAX_ERROR_CHARS` | `cwe770_error_values_do_not_grow_the_message_unboundedly` |
| `new`: ports and nets loops, `sigs` map, `vals` (`vec![ZERO; total]`), `is_input_bit`, `is_clock` | declared bits and names | format caps: `MAX_FLAT_BITS` (8M bits), names <= 256 bytes; one lane word (1 or 8 bytes) per bit | `cwe770_at_the_bit_budget_the_lane_words_are_the_only_big_allocation`, `cwe770_over_the_bit_budget_*` |
| `new`: `is_input_bit` fill | port widths | sum of port widths <= declared bits | same |
| `new`: instance loop, `comb`/`flops` vectors, `pin()` lookups | cells | `MAX_FLAT_CELLS` (100k); O(1) map lookups per pin | `cwe770_cell_count_limit_is_the_formats`, `cwe400_770_the_largest_accepted_netlist_builds_and_runs` (ignored, release) |
| `new`: per-flop clock check | flops | O(1) table lookup (was O(signals) per flop) | `cwe407_clock_check_is_linear_in_flops_times_signals_free` |
| `new`: `flop_index` | flops | O(flops) one-time | `cwe407_load_state_named_is_linear_in_flops_plus_names` |
| `levelize`: `driver`, `indeg`, `fanout`, `ready`, `order` | bits, cells, edges (<= 4 per cell) | iterative Kahn, O(cells + edges); no recursion | `cwe674_longest_accepted_chain_does_not_touch_the_stack`, `cwe407_levelization_is_linear_for_wide_fanout_and_diamonds` |
| `settle`: pass loop and inner `async_flops` loop | async feedback depth | passes <= min(`4*flops+16`, `MAX_SETTLE_WORK / pass_cost`) | `cwe400_async_chain_*`, `cwe20_async_feedback_that_never_settles_*` |
| `eval_comb` loop | cells | one pass over `comb` per settle pass | `cwe400_settle_cost_is_a_single_pass_when_nothing_is_asynchronous` |
| `set_input_lanes`: `Sig` clone, `updates` vector, flop loop, `range` zip | port width (<= 65 536); flops | width checked against `lanes.len()` first; `updates` <= flops | `cwe770_widest_legal_port_runs_in_both_lane_modes`, `cwe20_wrong_lane_vector_lengths_are_rejected` |
| `set_input`: `lanes` vector | port width, only if <= 64 | `WidthTooLarge` past 64, before allocating | `cwe20_wide_ports_cannot_be_used_as_u64` |
| `state`, `flop_names`, `load_state` loops | flops | O(flops); `load_state` length must equal flops | `cwe20_state_vectors_of_the_wrong_length_are_rejected` |
| `load_state_named`: `staged` copy, loop over caller pairs | flops + caller list | O(flops + pairs) with the name index; the caller's own list length | `cwe407_load_state_named_is_linear_in_flops_plus_names`, `observed_load_state_named_with_repeated_names_is_last_write_wins` |
| `read_lanes`: `to_vec` | port width | <= `MAX_WIDTH` | `cwe770_widest_legal_port_runs_in_both_lane_modes` |
| `read_lane`: bit loop | port width | <= 64 (`WidthTooLarge` otherwise) | `cwe20_wide_ports_cannot_be_used_as_u64` |
| `Clone` of the simulator | whole state | linear copy | `cwe674_cloning_and_dropping_a_deep_simulator_is_not_recursive` |

## `OBSERVED:` behaviours

Surprising but harmless; each is pinned by a test so a change is deliberate.

1. `hostile_cwe20_input_validation::observed_after_unstable_the_inputs_stay_applied_and_state_is_not_rolled_back`:
   after `HnlError::Unstable` the input write and the partial settle are not
   rolled back; discard the simulator after that error.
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
