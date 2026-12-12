# hnl-flat (HNLF)

HNLF is the **canonical flat netlist format**: a flat, integer-indexed,
line-based text format for one synchronous gate-level circuit, with exactly one
valid byte spelling per netlist. The SHA-256 of the file therefore names the
design, and proofs, simulation and fabrication cite it as
`hnlf-sha256:<hex>`.

This crate is **slices 1 and 2** of issue #21039: the value model, the strict
reader, the canonical writer, the identity function, a small reference model
of the cycle semantics, and (cargo feature `hnl`) the conversions to and from
HNL. The normative description is
[`code/specs/hnl-flat-format.md`](../../../specs/hnl-flat-format.md); this
README is about the code. The default build has no third-party dependencies
(the only dependency is the in-repo `coding_adventures_sha256`); the `hnl`
feature adds the in-repo `gate-netlist-format` (and through it serde). No
`unsafe`, no recursion.

## Where it fits

```
hnl-builder (Rust, trusted) --finish()--+
                                        +--> Netlist --from_netlist()--> FlatNetlist --write()--> HNLF bytes
HNL JSON (untrusted) --strict reader----+    (feature `hnl`)                                          |
                                                                                                       |
     HNLF bytes --read()--> FlatNetlist --+--> hardware-vm::hnl simulator                              |
                                          +--> hnl-aig --> hw-proof (VER18)                            |
                                          +--> hnl-verilog --> Tiny Tapeout                            |
     identity(bytes) = hnlf-sha256:<hex>  <--------------------------------------------------------------+
```

The box in the middle is `read`, `write`, `identity`, `Machine`; `from_netlist`
and `to_netlist` (feature `hnl`) are the arrows from and back to HNL.
Everything to the right (consumers) is a later slice.

## The format in one screen

```
hnlf 1 counter2 3 3 1 2 2 3 2     header: top PI IB PO OB F C N
i clk 1                           input ports (ids 2, 3, 4)
i rst 1
i en 1
o q 2 5 6                         output q, 2 bits, reading ids 5 and 6
f DFF_R 7 2 3                     flop: D=7, CLK=2, R=3     (Q id 5)
f DFF_R 9 2 3                     flop: D=9, CLK=2, R=3     (Q id 6)
c XOR2 5 4                        cell id 7 = q0 ^ en
c AND2 5 4                        cell id 8 = q0 & en
c XOR2 6 8                        cell id 9 = q1 ^ t
n 5 q 0                           symbols: id 5 is q[0], id 6 is q[1]
n 6 q 1
end
```

Ids are assigned by position: `0` and `1` are constants, then the input bits,
then the flop outputs, then the cell outputs. A cell may only read *smaller*
ids, so a combinational loop cannot be written down, and every id has exactly
one driver by construction. The source files explain each rule and the attack
it stops; start at `src/lib.rs`, then `src/model.rs`, `src/read.rs`.

## Usage

```rust
use hnl_flat::{identity, read, read_with_identity, write, Limits, Machine};

let bytes: &[u8] = b"hnlf 1 t 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc NOT 2\nend\n";

// Untrusted input: use the default policy (about 10x the largest planned chip).
let net = read(bytes, &Limits::default())?;
assert_eq!(net.cells.len(), 1);

// One spelling: the writer reproduces the input exactly.
assert_eq!(write(&net)?, bytes);

// The design identity cited by proofs and receipts.
println!("{}", identity(bytes)); // hnlf-sha256:<64 hex digits>

// Better: validate and name the very same bytes in one call, so a consumer
// cannot hash a different buffer than the one it parsed.
// (tests/observed.rs: observed_read_with_identity_hashes_exactly_the_validated_bytes)
let (same_net, id) = read_with_identity(bytes, &Limits::default())?;
assert_eq!(same_net, net);
assert_eq!(id, identity(bytes));

// The reference model of the cycle semantics (spec 1.5). The input vector
// has exactly `IB` entries (`u[i]` is input id `2 + i`; the clock's entry is
// required but ignored); a wrong length is a `MachineError`, never padded.
let m = Machine::new(&net)?;
assert_eq!(m.outputs(&[true]).unwrap(), [false]); // NOT 1 = 0
# Ok::<(), Box<dyn std::error::Error>>(())
```

Raising a `Limits` field (up to `Limits::CEILING`, which `read` and `write`
enforce) widens the attack surface: every bound in the audit tables below
scales with the limits.

Consumer guidance: a consumer that allocates per input id (an AIG importer, a
simulator) must size its budget from `max_bits`, not from the file length. A
file of 16 short `i` lines can declare 65,536 input ids at the default limits.

## Conversions (feature `hnl`)

```toml
hnl-flat = { path = "../hnl-flat", features = ["hnl"] }
```

Only with the feature does the crate depend on `gate-netlist-format`; the
default build is unchanged (the feature only adds items).

```rust
# #[cfg(feature = "hnl")] {
use gate_netlist_format::{Direction, Instance, Module, NetSlice, Netlist, Port};
use hnl_flat::{from_netlist, to_netlist, write, identity};

let mut m = Module::new("inv");
m.ports = vec![
    Port { name: "a".into(), direction: Direction::Input, width: 1 },
    Port { name: "y".into(), direction: Direction::Output, width: 1 },
];
m.instances = vec![Instance::new("g", "NOT")
    .connect("A", NetSlice::single("a", 0))
    .connect("Y", NetSlice::single("y", 0))];
let mut nl = Netlist::new("inv");
nl.modules.insert("inv".into(), m);

let flat = from_netlist(&nl)?;            // spec 5.1, steps 1-9
let bytes = write(&flat)?;                // canonical HNLF
println!("{}", identity(&bytes));         // the design's name
let back: Netlist = to_netlist(&flat)?;   // spec 5.2: one module, nets `hnlf_<id>`
# }
# Ok::<(), Box<dyn std::error::Error>>(())
```

- `from_netlist(&Netlist)` uses `Limits::CEILING`; `from_netlist_with(&Netlist,
  &Limits)` refuses any result above a caller's limits.
- The hierarchy is checked before it is flattened: the hierarchical
  `validate()` first (so a duplicate port name in a child, an input left
  unconnected by its parent, or a child driving its own input is refused, not
  resolved by `flatten()`), then `check_declarations`: a port or net name
  declared twice in a module reachable from the top (`DuplicateDeclaration`,
  e.g. a net that shadows a port) and an `inout` port at any depth
  (`InoutPort`). Unknown cell types, missing tops, dangling connections
  and recursion now surface as `Invalid` (rules R1, R2, R3, R6, R7, R11)
  rather than `Flatten`.
- Every step-8 refusal is its own `ConvertError` variant (`Latch`,
  `TriStateBuffer`, `ClockNotTopInput`, `MultipleClocks`, `ClockUsedAsData`,
  `ResetNotIndependent`, ...); R8, R9 and R10 from `validate` are
  `MultipleDrivers`, `UndrivenRead` and `CombinationalLoop`. Names are echoed
  escaped and capped at 32 bytes.
- Ordering is deterministic: flops sorted bytewise by flattened name, cells by
  Kahn with the smallest name first (a min-heap of name ranks). Caveat: if two
  hierarchy paths flatten to the same string, `flatten()` itself picks the
  survivor by declaration order (pinned by
  `convert_determinism::flatten_name_clashes_make_the_result_depend_on_declaration_order`).
- Two cases the spec did not spell out and the code decides: a flop whose `Q`
  pin is unconnected is refused (`FlopWithoutQNet`: no net, no symbol name),
  and `to_netlist` returns a `Result` (it validates, refuses ports whose name
  starts with `hnlf_`, and bounds its output by the HNL flatten limits).
- Tests (`--features hnl`): `convert_golden` (the spec example is byte-exact),
  `convert_lockstep` (spec 5.3 against `hardware-vm`'s `HnlSimulator`, seven
  designs), `convert_determinism` (30 shuffled rebuilds per design),
  `convert_hostile` (one test per refusal, hierarchy defects, the ceilings, a 64 KiB stack),
  `convert_fuzz` (a seeded structured generator with 25 defect kinds, no
  `rand`; `HNLF_FUZZ_ITERS`, default 120).
- Lock-step note: `HnlSimulator` settles under all-zero inputs at power-up,
  while `Machine` starts from the caller's state, so the harness starts
  `Machine` from the simulator's state.

Still pending from spec section 7: the `q_eff` table "in the AIG importer"
(it does not exist yet; this crate's `Machine` is tested row by row in
`tests/semantics.rs`).

## Quality gates (ING00 section 9)

Measured with LLVM source-based coverage on the debug test build (the two
release-only `#[ignore]` scale tests are *not* in these numbers):

```bash
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch" \
  LLVM_PROFILE_FILE=cov/p-%p-%m.profraw cargo test --locked -p hnl-flat
llvm-profdata merge -sparse cov/*.profraw -o cov/all.profdata
llvm-cov report --show-branch-summary --instr-profile=cov/all.profdata <test binaries> hnl-flat/src/*.rs
```

| Gate | Result |
|---|---|
| Line coverage (`src/`) | 99.83% (1,158 lines, 2 missed: the `InputTooLarge` output-size path of `write`, which only the ignored release test reaches, and the `?` on a `fmt` write in `Display`) |
| Branch coverage (`src/`) | 99.55% (224 branches, 1 missed: the same output-size branch of `write`) |
| Function coverage | 100% |
| `cargo clippy -p hnl-flat --all-targets [--features hnl] -- -D warnings` | clean (both) |
| `cargo fmt -p hnl-flat --check` | clean |
| `#![forbid(unsafe_code)]` | yes (lib.rs); analyzer `unsafe_code=absent` |
| Capability analyzer, `--check-module`, `--verify-cert effect_certificate.json` | pass (no capabilities; label `proved`; certificate re-emitted for 0.2.0) |
| Coverage of the conversions (`--features hnl`: `src/convert/*.rs`, `src/sort.rs`) | lines 98.61% (862 lines, 12 missed), branches 95.76% (118, 5 missed); `error.rs`, `mod.rs`, `to_netlist.rs` and `sort.rs` are 100%; the misses are in `from_netlist.rs`'s defensive refusals that `validate` makes unreachable (a second driver, an undriven read) |
| Tests | without the feature: 152 pass (2 `#[ignore]`, release-only); with `--features hnl`: 239 pass (2 ignored); all pass in debug and release |

The two ignored tests (`a_file_near_every_ceiling_round_trips`,
`the_writer_refuses_counts_and_sizes_above_the_ceilings`) run in `BUILD` with
`cargo test --release -- --ignored`. The byte-mutation fuzzer runs
`HNLF_FUZZ_ITERS` iterations (default 30,000; 400,000 were run in release
during development with no panic and no round-trip failure).

## Weakness matrix

One row per class in `code/specs/data/weakness-registry-v2/lanes/rust.json`
(44 classes). Status is one of `excluded (analyzer)`, `attacked: tested`,
`not applicable` or `pending: <closure>`. Nothing here is claimed "proved":
the Warrant proofs (W1/W2) have not landed, and the strongest claim any row
makes is `tested` or `bounded` by a named test.
Test names are `file::function` under `tests/`.

| Class | Status | Attack test | What closes it |
|---|---|---|---|
| rust.cwe-416 Use After Free | excluded (analyzer) | analyzer line in BUILD (`unsafe_code=absent`) | `#![forbid(unsafe_code)]`; no `unsafe` in `src/` |
| rust.cwe-787 Out-of-bounds Write | excluded (analyzer) | same | `forbid(unsafe_code)`; safe indexing only, every index range-checked before use |
| rust.cwe-125 Out-of-bounds Read | attacked: tested | `roundtrip_fuzz::byte_mutation_fuzz_never_panics_and_accepted_inputs_round_trip`, `every_prefix_and_every_single_byte_deletion_of_the_counter_is_handled`, `hostile_structure::out_of_range_ids` | every id is compared with `T` (or the cell's own id) *before* it is stored; later checks index only stored ids |
| rust.cwe-415 Double Free | excluded (analyzer) | same as 416 | no `unsafe`, no manual drops |
| rust.cwe-476 NULL Dereference | excluded (analyzer) | same as 416 | no raw pointers; `Option` handled by `match`/`is_some_and` |
| rust.cwe-190 Integer Overflow to Buffer Boundary | attacked: tested | `hostile_header_lies::ten_digit_counts_never_overflow`, `counts_whose_sums_exceed_32_bits_but_not_their_limits`, `hostile_structure::a_cell_before_its_inputs_exist_is_rejected_not_wrapped` | integers are lexed into `u64` from at most 10 digits (< 2^34); every value is compared with its limit before any narrowing; products are `u64` (< 2^51) |
| rust.cwe-78 OS Command Injection | not applicable | none | no process API; `required_capabilities.json` is empty |
| rust.cwe-89 SQL Injection | not applicable | none | no query language |
| rust.cwe-22 Path Traversal | not applicable | none | no path or file access; the reader takes a byte slice |
| rust.cwe-79 XSS | not applicable | none | no HTML output |
| rust.cwe-117 Log Injection | attacked: tested | `hostile_diagnostics::echo_escapes_control_and_non_ascii_bytes`, `echo_is_capped_at_32_bytes`, `all_error_kinds_render_without_raw_input` | echo is at most 32 input bytes, escaped to `0x20..=0x7E`; messages are built from the kind, numbers and that echo |
| rust.cwe-330 Insufficiently Random Values | not applicable | none | nothing in the library is random; the test PRNG (xorshift) is for reproducible fuzzing, not secrecy |
| rust.cwe-362 Race Condition | not applicable | none | no shared state, no threads, no interior mutability in `src/` |
| rust.cwe-367 TOCTOU | not applicable | none | no file system; the reader works on one immutable slice |
| rust.cwe-94 Code Injection / Eval | not applicable | none | the format is data; nothing is evaluated except by the explicit reference `Machine` over a validated value |
| rust.cwe-116 Improper Output Encoding | attacked: tested | `writer_limits::refuses_bad_names`, `roundtrip_fuzz::writer_and_reader_agree_on_validity` | the writer validates every name against the grammar before emitting, so no name can add a line or a token |
| rust.cwe-409 Decompression Bomb | attacked: tested | `hostile_header_lies::huge_declared_counts_with_a_tiny_file_at_the_ceilings`, `allocation_stays_proportional_to_the_input_when_the_body_lies` | the size-consistency inequality (spec 3 step 3) runs before allocation, so memory is at most a small constant times the input length |
| rust.cwe-1333 ReDoS | not applicable | none | no regular expressions; the lexer is a one-pass scan |
| rust.cwe-502 Deserialization of Untrusted Data | attacked: tested | all `hostile_*` files, `roundtrip_fuzz` | a closed grammar, a closed set of kinds, fixed value types, no serde, no object graph, no type tags chosen by the input |
| rust.cwe-327 Risky Crypto Algorithm | attacked: tested | `counter_example::identity_of_known_vectors`, `counter_identity_is_pinned` | only SHA-256 (in-repo crate) over the bytes, pinned by known-answer vectors; no other crypto |
| rust.cwe-326 Inadequate Encryption Strength | not applicable | none | no encryption |
| rust.cwe-400 Uncontrolled Resource Consumption | attacked: tested | `hostile_header_lies::*`, `hostile_resources::*`, `examples/worst_case.rs` | hard ceilings, size check before allocation, single pass; see the audit and worst-case tables |
| rust.cwe-674 Uncontrolled Recursion | attacked: tested | `hostile_resources::a_maximum_size_default_file_reads_writes_and_hashes_on_a_64k_stack`, `the_deepest_forward_dependency_chain_is_rejected_without_recursion`, `many_symbols_sort_without_recursion` | no recursion anywhere, including the sort (hand-written bottom-up merge sort); run on a 64 KiB stack |
| rust.cwe-407 Inefficient Algorithmic Complexity | attacked: tested | `hostile_resources::all_symbols_equal_is_the_worst_case_for_hash_flooding_and_is_just_a_sort`, `a_thousand_long_names_with_a_shared_prefix_sort_quickly`, `every_flop_and_every_cell_checked_state_independence_is_linear` | sort-based uniqueness (worst case = average case, no hash function to flood); state-independence is one bit per cell, not a walk per flop |
| rust.cwe-208 Observable Timing Discrepancy | not applicable | none | netlists are public data; early exit on the first error is intended |
| rust.cwe-1321 Prototype Pollution | not applicable | none | no dynamic objects |
| rust.cwe-20 Improper Input Validation | attacked: tested | `hostile_spelling::*`, `hostile_structure::*`, `roundtrip_fuzz::*` | every spelling and structural rule of spec 2 and 3 has a rejecting test and an accepting test |
| rust.cwe-843 Type Confusion | excluded (analyzer) | same as 416 | no `unsafe`/transmute; kinds are closed enums |
| rust.cwe-704 Incorrect Type Conversion or Cast | attacked: tested | `hostile_structure::a_cell_before_its_inputs_exist_is_rejected_not_wrapped`, `hostile_header_lies::ten_digit_counts_never_overflow` | every `as u32` follows a comparison with a value below 2^23; see the cast audit in the loop and allocation table |
| rust.unsafe-not-forbidden | excluded (analyzer) | analyzer line in BUILD | `#![forbid(unsafe_code)]` in `src/lib.rs` |
| rust.unsafe-in-dependency-closure | pending: dependency-closure analyzer scan (LGE-RUST-HARDEN) | the analyzer prints `unanalyzed_dependencies=1` (2 with the `hnl` feature: `gate-netlist-format` is also unanalyzed) | the closure is `coding_adventures_sha256` and its dependency `coding_adventures_zeroize`; `zeroize` contains `unsafe` (volatile writes) and is checked by its own package CI, not by this crate's analyzer run |
| rust.panic-as-error-model | attacked: tested | `roundtrip_fuzz::byte_mutation_fuzz_never_panics_and_accepted_inputs_round_trip`, `random_garbage_never_panics` | rejection is always `Err(HnlfError)`; the fuzzers run `read` under `catch_unwind` and fail on any panic |
| rust.panic-reason-conflation | attacked: tested | every `expect(..., Kind, line)` in `hostile_*` | a closed `ErrorKind` enum; no path uses a panic to mean "invalid input" |
| rust.arithmetic-overflow-profile | attacked: tested | `hostile_header_lies::ten_digit_counts_never_overflow` (runs in debug and release: BUILD runs both) | all header arithmetic is `u64` on values below 2^34; no shifts on input-derived amounts |
| rust.lossy-as-casts | attacked: tested | as 704 | casts are listed in the audit table; each is preceded by a range check |
| rust.indexing-and-slicing-panics | attacked: tested | `roundtrip_fuzz::every_single_byte_substitution_of_the_counter_is_handled`, `every_prefix_and_every_single_byte_deletion_of_the_counter_is_handled` | slice bounds come from `position`/length checks; array indices are ids already compared with `T` |
| rust.allocation-size-and-failure-abort | attacked: tested | `hostile_header_lies::*` (counting allocator: at most 2 KiB for a lying header; at most 16 x input for a lying body) | the size check precedes every sized allocation; the writer's output buffer is capped by a per-line size check |
| rust.counter-reset-not-validated | not applicable | none | the crate has no counter; R/S pins are validated as state-independent ids (`hostile_structure::reset_reading_a_flop_or_a_cell_that_reads_a_flop`) |
| rust.public-state-fields | attacked: tested | `writer_limits::refuses_*`, `roundtrip_fuzz::writer_and_reader_agree_on_validity` | `FlatNetlist` fields are public by spec (1.8), so `write`, `validate` and `Machine::new` re-check every invariant and refuse an invalid value |
| rust.build-script-and-proc-macro-supply-chain | not applicable | none | no `build.rs`, no proc macros, no third-party crates |
| rust.dependency-lock-and-advisories | not applicable | none | BUILD uses `--locked`; `Cargo.lock` is committed and was updated by cargo only | the default build has zero third-party dependencies; with `hnl`, serde arrives through `gate-netlist-format` (dev-dependencies `hnl-builder` and `hardware-vm` are tests only) |
| rust.feature-flag-behaviour-change | attacked: tested | BUILD runs the whole suite without and with `--features hnl`; the slice-1 tests run unchanged under the feature | the `hnl` feature only adds items (`mod convert` and its re-exports); no existing signature or behaviour depends on it |
| rust.toolchain-and-msrv-pin | pending: declare `rust-version` (repo-wide LGE-RUST-HARDEN) | none | CI pins the toolchain (`mise.toml`); this crate does not declare an MSRV |
| rust.profile-dependent-behaviour | attacked: tested | BUILD runs debug and `--release`; fuzzers run unchanged in both | no `debug_assert!` guards a safety property; no `overflow-checks`-dependent arithmetic |

Summary: 6 `excluded (analyzer)`, 21 `attacked: tested`, 15 `not applicable`,
2 `pending`.

## Loop and allocation audit

Lesson: every loop and every allocation sized by input must be listed with its
bound. `bytes` is the input length; `PI PO IB OB F C N` are the header counts
(already limited, and bounded by `bytes` through the size check);
`K = PI + PO + N` is the number of names.

### Reader (`src/read.rs`, `src/lex.rs`, `src/sort.rs`)

| Site | Loop / allocation | Bound |
|---|---|---|
| header window | scan for `\n` | at most 341 bytes |
| `Line::word` | scan to next space | each byte of a line once; `O(bytes)` in total |
| `Line::int` | digit check and fold | length checked first, then at most 10 digits |
| `check_name` | grammar scan | length checked first, then at most 256 bytes |
| `Cursor::next_line` | scan for `\n` | each byte once |
| header limit and relation checks | two fixed arrays | 7 and 5 iterations |
| `i` / `o` / `f` / `c` / `n` loops | one iteration per line | `PI`, `PO`, `F`, `C`, `N`; each `<= bytes/6`, `/6`, `/10`, `/8`, `/8` |
| `o` id loop | `width` iterations per port | widths sum to `OB` (checked before reading), `OB <= bytes/2` |
| cell input loop | `kind.arity()` | at most 4 per cell |
| clock check after `f` | `contains` over every output id, then flop pins | `O(OB + F)` |
| reset check after `c` | flop `r`, `s` lookups | `O(F)`, two array reads per flop |
| `offset_of_line` | scan for the line start | `O(bytes)`, **error path only**, once |
| `first_duplicate` (ports) | index array + scratch (4 bytes each); `ceil(log2 n)` rounds of `n` steps; one `windows(2)` pass | `n = PI + PO <= 131,072`; each comparison at most 256 bytes |
| `first_duplicate` (symbols) | same | `n = N <= 5,242,880`; each comparison at most 256 + 4 bytes |
| `inputs` Vec | `with_capacity(PI)` | `PI <= min(max_ports, bytes/6)` |
| `outputs` Vec | `with_capacity(PO)` | `PO <= min(max_ports, bytes/6)` |
| per-output ids Vec | `with_capacity(width)` after the width checks | `width <= OB <= bytes/2`, 4 bytes each |
| `flops` Vec | `with_capacity(F)` | `F <= min(max_flops, bytes/10)` |
| `cells` Vec, `cell_indep` | `with_capacity(C)` | `C <= min(max_cells, bytes/8)` |
| per-cell `ins` Vec | `with_capacity(arity)` | at most 4 |
| `symbols` Vec | `with_capacity(N)` | `N <= min(max_symbols, bytes/8, F + C)` |
| names (`String`) | one per name | at most 256 bytes each; total at most `bytes` |
| error value | `escape_token` | at most 32 input bytes, 128 output bytes |
| the ids themselves | none allocated | `IB` and `T` are never materialised by the reader |

Casts (`as`): `u64 -> u32` for ids happens only after `id < T` (or `id < own`,
or `id < q0`), where `T < 2^23` at the ceilings; `u64 -> usize` for `Vec`
capacities happens after the limit and size checks; `usize -> u64` widenings
are lossless; `x as char` in `escape_token` applies to a byte in `0x20..=0x7E`.

### Writer and validator (`src/write.rs`, `src/validate.rs`)

| Site | Loop / allocation | Bound |
|---|---|---|
| `validate` counts | 7 comparisons, then one loop per section | list lengths, which the first comparisons bound by the ceilings |
| `validate` cell loop | `cell_indep` Vec, one bool per cell | `C <= 4,194,304` bytes |
| `validate` clock checks | `contains` over output ids and flop pins | `O(OB + F)` |
| `first_duplicate` | as in the reader | as above |
| `write` output Vec | grows by doubling | capped: the size is checked after every line, so it can exceed `max_bytes` by at most one line (about 0.5 MiB) before the error |
| `push_int` | at most 20 digits | constant |
| error values | `to_string` of one id | at most 10 digits |

### Reference model (`src/sim.rs`)

| Site | Loop / allocation | Bound |
|---|---|---|
| `Machine::new` | `validate`, then `Vec<bool>` of `F` | ceilings |
| `values` | `val` of `T` bools; two passes over the cells; `q_eff` of `F` | `O(T + C*4 + F)` per call, no iteration to a fixed point |
| `outputs` / `step` | a `Vec<bool>` of `OB` and of `F` | `O(OB + F)` |

### Conversions (`src/convert/`, feature `hnl`)

`L` is the `Limits` passed to `from_netlist_with` (at most `Limits::CEILING`);
`FC` and `FB` are the HNL flatten limits (`MAX_FLAT_CELLS` 100,000,
`MAX_FLAT_BITS` 1,000,000). `flatten` and `validate` run first and bound the
rest.

| Site | Loop / allocation | Bound |
|---|---|---|
| hierarchical `validate` (before `flatten`) | in `gate-netlist-format`, once over the unflattened netlist | `MAX_MODULES`, its size checks (run before the bit-level rules), `MAX_DIAGNOSTICS_PER_RULE`; no flattening, so no amplification |
| `check_declarations` | explicit stack from the top, each module visited once (a `HashSet` of names); per module one pass over ports, nets and instances, plus a name set of `ports + nets` entries | `O(declarations + instances)` over the modules `validate` has just bounded; no recursion |
| `flatten`, flat `validate` | in `gate-netlist-format` | `FC`, `FB`, `MAX_HIER_DEPTH` 64, names 256 bytes |
| name checks (top, ports, symbols) | grammar scan | length first, then at most 256 bytes per name |
| `collect_ports` | one pass over the top module's ports | `L.max_ports`, widths `<= MAX_WIDTH` 4096; refused above `L.max_bits` |
| `Space::new` | one entry per port and net, base offsets | declared bits `<= FB`, checked before allocating |
| `drive` / `Pins::rd` | one slot per bit | `FB` |
| `classify` | one pass over instances | `FC` |
| flop and cell name sorts | `sorted_indices` (non-recursive merge sort), index array of 4 bytes each | `n <= FC`; each comparison at most 256 bytes |
| duplicate-name scan | one `windows(2)` pass over the sorted order | `n <= FC` |
| `kahn` | in-degree array, readers lists, min-heap of `u32` ranks; each cell pushed and popped once | `O(C log C)`, `C <= FC`; edges at most 4 per cell |
| clock and reset checks | one pass over flops and cell inputs; reset independence is a single bit per cell | `O(F + 4C)` |
| output `FlatNetlist` | `Vec`s sized from the counts above | within `L` (checked before allocating) |
| `to_netlist` | validates first, then bounds the instance, net-bit and width counts against the flatten limits **before allocating**; `net_of` is a binary search over input port starts | `O(T log PI)`, output at most `FC` instances |
| error values | `echo` | at most 32 input bytes, escaped |

Nothing recurses (`tests/convert_hostile.rs` converts a 100,000-cell chain on
a 64 KiB stack).

## Worst case at the limits

`cargo run --release -p hnl-flat --example worst_case` runs each scenario in
its own process and prints this table (a counting global allocator gives the
exact peak heap above the input; RSS is `VmHWM` from `/proc/self/status` for
the whole process, which also holds the generated input and, for the write
rows, the value and the output). The bar is about 2 s and 256 MB.

| scenario | op | input | time | heap (peak, above input) | RSS (process peak) |
|---|---|---|---|---|---|
| default_max | read | 4.0 MB | 20 ms | 8.5 MB | 18 MB |
| default_max | write | 4.0 MB | 10 ms | 4.2 MB | 22 MB |
| default_max | identity | 4.0 MB | 22 ms | 0.0 MB | 22 MB |
| default_bits | read | 0.4 MB | 1 ms | 0.3 MB | 3 MB |
| default_bits | write | 0.4 MB | 1 ms | 0.5 MB | 3 MB |
| default_bits | identity | 0.4 MB | 2 ms | 0.0 MB | 3 MB |
| default_names | read | 0.5 MB | 1 ms | 0.6 MB | 3 MB |
| default_names | write | 0.5 MB | 1 ms | 0.6 MB | 4 MB |
| default_names | identity | 0.5 MB | 3 ms | 0.0 MB | 4 MB |
| default_symbols | read | 3.4 MB | 21 ms | 7.7 MB | 15 MB |
| default_symbols | write | 3.4 MB | 12 ms | 4.2 MB | 18 MB |
| default_symbols | identity | 3.4 MB | 19 ms | 0.0 MB | 18 MB |
| ceiling_max | read | 64.4 MB | 352 ms | 137.7 MB | 270 MB |
| ceiling_max | write | 64.4 MB | 190 ms | 67.1 MB | 328 MB |
| ceiling_max | identity | 64.4 MB | 368 ms | 0.0 MB | 328 MB |
| ceiling_bits | read | 7.3 MB | 19 ms | 4.2 MB | 14 MB |
| ceiling_bits | write | 7.3 MB | 12 ms | 8.4 MB | 21 MB |
| ceiling_bits | identity | 7.3 MB | 41 ms | 0.0 MB | 21 MB |
| ceiling_symbols | read | 44.9 MB | 297 ms | 97.8 MB | 185 MB |
| ceiling_symbols | write | 44.9 MB | 181 ms | 67.1 MB | 223 MB |
| ceiling_symbols | identity | 44.9 MB | 249 ms | 0.0 MB | 223 MB |
| ceiling_names | read | 34.3 MB | 111 ms | 40.1 MB | 79 MB |
| ceiling_names | write | 34.3 MB | 68 ms | 39.5 MB | 112 MB |
| ceiling_names | identity | 34.3 MB | 189 ms | 0.0 MB | 112 MB |
| ceiling_cells_names | read | 67.1 MB | 740 ms | 245.1 MB | 478 MB |
| ceiling_cells_names | write | 67.1 MB | 484 ms | 67.1 MB | 528 MB |
| ceiling_cells_names | identity | 67.1 MB | 436 ms | 0.0 MB | 528 MB |
| ceiling_flops_cells | read | 44.0 MB | 337 ms | 184.5 MB | 340 MB |
| ceiling_flops_cells | write | 44.0 MB | 117 ms | 67.1 MB | 383 MB |
| ceiling_flops_cells | identity | 44.0 MB | 293 ms | 0.0 MB | 383 MB |
| convert_max (50,000 flops + 49,990 chained BUFs, `hnl`) | from_netlist | n/a | 998 ms | 91.8 MB | 207 MB |
| convert_max | write | n/a | 8 ms | 4.2 MB | 207 MB |
| convert_max | to_netlist | 2.1 MB | 57 ms | 62.1 MB | 207 MB |
| convert_long_names (12,000 + 12,000, 200-byte names, `hnl`) | from_netlist | n/a | 281 ms | 60.5 MB | 124 MB |
| convert_long_names | write | n/a | 4 ms | 4.2 MB | 111 MB |
| convert_long_names | to_netlist | 2.9 MB | 15 ms | 15.1 MB | 111 MB |
| convert_wide (999,924 input bits, `hnl`) | from_netlist | n/a | 33 ms | 24.1 MB | 27 MB |
| convert_wide | write | n/a | 0 ms | 0.0 MB | 27 MB |
| convert_wide | to_netlist | n/a | 0 ms | 0.0 MB | 27 MB |
| header lie: huge counts, tiny file (ceiling) | read (rejects) | 0.0 MB | 0 ms | 0.0 MB | 2 MB |
| header lie: 4M cells, tiny file (ceiling) | read (rejects) | 0.0 MB | 0 ms | 0.0 MB | 2 MB |
| header lie: 10-digit counts | read (rejects) | 0.0 MB | 0 ms | 0.0 MB | 2 MB |
| header lie: PI > IB | read (rejects) | 0.0 MB | 0 ms | 0.0 MB | 2 MB |
| header lie: 64 MiB with no newline | read (rejects) | 67.1 MB | 0 ms | 0.0 MB | 68 MB |
| header lie: 64 MiB + 1 (over max_bytes) | read (rejects) | 67.1 MB | 0 ms | 0.0 MB | 68 MB |

How to read it:

- **Conversions** (`--features hnl`; `cargo run --release -p hnl-flat
  --features hnl --example worst_case`): the HNL value is built before the
  measurement, so "input" is n/a (the `to_netlist` row shows the bytes it
  converts back). The HNL flatten limits (100,000 cells, 1,000,000 bits)
  already cap the input, so the conversions stay inside the bar everywhere:
  at most 1.0 s and 207 MB process RSS (which includes the generated HNL
  value). Unlike the reader, the conversions do not need the 0.5 GB budget.

- **Default limits** (the reader policy): the largest realistic file (4 MB:
  100,000 flops, 100,000 cells, 40,000 symbols) reads in about 20 ms using
  about 9 MB of heap. Well inside the bar.
- **Hard ceilings are opt-in and can need about 0.5 GB.** Read this before
  raising a limit. The defaults are far inside the bar of 256 MB and 2 s (the
  measured worst case at the default limits is 27 MB and 58 ms), but at
  `Limits::CEILING` the worst valid file is *not* `ceiling_max`. The two
  scenarios that are worse:
  - `ceiling_cells_names`: 4,194,304 `c BUF 0` lines and 2,047,579 short
    base-52 names, a valid 67 MB file. It reads in 0.74 s here (1.38 s in the
    security review's measurement on a slower or busier machine) with 245 MB
    requested and a **478 MB peak RSS** (528 MB for the write row, which also
    holds the 67 MB output).
  - `ceiling_flops_cells`: 1,048,576 flops and 4,194,304 cells, 44 MB, 0.34 s,
    185 MB requested, **340 MB peak RSS**.

  The "heap" column is the sum of *requested* sizes from a counting
  allocator, not malloc chunks: a 4 to 16 byte `Vec` or a 1 to 3 byte
  `String` really occupies a 32-byte chunk, so RSS is well above the counted
  heap when records are tiny. The time stays under the 2 s bar everywhere; the
  memory does not stay under 256 MB at the ceilings. The per-cell `Vec` and
  per-name `String` of the value model are the cost (Known LOW findings, item
  2). A consumer that lifts the limits to the ceilings must budget about
  0.5 GB.
- **Max names for the sort**: 131,072 names of 256 bytes (the maximum port
  count in both directions) sort in about 0.1 s; 700,000 symbols
  (`ceiling_max`) sort within the 0.36 s read, and the 2,047,579 symbols
  of `ceiling_cells_names` within its 0.74 s read.
- **Max output bits**: `ceiling_bits` (1,048,576 input bits and as many
  output ids) takes about 20 ms and 4 MB of heap, because bits are only
  stored for outputs and inputs are never materialised.
- **Header lies**: every rejection is microseconds and allocates nothing
  (`hostile_header_lies` asserts at most 2 KiB with a counting allocator).

## Known LOW findings

1. **Deferred diagnostics rescan the input.** The clock check, the reset check
   and the duplicate-name checks know their line from the counts; the byte
   offset is recovered by one scan of the input on the error path only. The
   success path never does it, and the offset is the start of the line, not
   of the token. (`observed::observed_deferred_errors_report_the_start_of_the_offending_line`)
2. **Memory per cell and per name.** The value model follows spec 1.8 (a list
   of ids per cell, a string per name), which costs about 48 bytes per cell
   and about 56 per symbol on the heap, and each small allocation is rounded
   up to a 32-byte malloc chunk. At the ceilings that is 138 MB requested for
   `ceiling_max` and 245 MB requested (478 MB RSS) for `ceiling_cells_names`
   (table above). A packed representation (one `Vec<u32>` arena with offsets
   for cell inputs, one byte arena for symbol names) is a possible future
   option; it would change the value model fixed by spec 1.8, so it is a model
   change, not a reader change, and is not done in slice 1.
3. **The writer can overshoot `max_bytes` by one line** before it reports
   `InputTooLarge`, so its buffer can briefly hold up to 64 MiB plus about
   0.5 MiB.
4. **The writer accepts what only a ceiling-configured reader accepts.** A
   symbol bit between 4096 and 65535 is valid for the writer (ceiling) but is
   rejected by `Limits::default()` (reader policy).
   (`observed::observed_the_writer_accepts_a_symbol_bit_the_default_reader_refuses`)
5. **Dependency closure.** `coding_adventures_sha256` depends on
   `coding_adventures_zeroize`, which contains `unsafe`. It is outside this
   crate's `forbid(unsafe_code)` and this crate's analyzer run (the analyzer
   reports `unanalyzed_dependencies=1`). Closure: the repo-wide dependency
   closure scan (LGE-RUST-HARDEN).
6. **`Machine` is a reference, not a simulator.** It allocates `O(T)` per
   call. Consumers that need speed implement spec 1.5 themselves and compare
   against it.
7. **The sort is hand-written.** The standard library's sorts are recursive
   inside (bounded depth); to keep "no recursion anywhere" literally true
   the crate uses its own bottom-up merge sort (`src/sort.rs`). It is
   tested on a 64 KiB stack at the default maximum symbol count.
8. **Symbols on cell ids are valid.** A consumer resolving state through
   symbols must check the id is a flop id (spec 1.7).
   (`observed::observed_a_symbol_may_name_a_cell_which_is_a_wire_not_state`)

## Spec questions

None of these changed behaviour; each reading is the conservative one and has
a pinning test.

- **Header window:** the spec said 352 bytes by counting eight integers; the header has seven, so the window is 341. Fixed in the spec and the reader.
- **Which clock error wins when one id is both on a `CLK` pin and elsewhere**:
  the spec lists the checks per section but not between a flop's own tokens.
  The reader checks, in token order, `d < T`, clock range, clock equality,
  then `r`, `s`; the deferred "clock is data" check comes after the last `f`
  line, outputs first, then flops in order (`d`, `r`, `s`).
  (`hostile_diagnostics::clock_check_comes_after_the_f_lines_and_before_the_c_lines`)
- **Kind of "wrong count"**: a line of a known kind where the header's counts
  require another is `CountMismatch`; an unknown tag is `UnknownLine`; running
  out of lines is `UnexpectedEof`.
- **Width sums that fall short** are reported at the last `i`/`o` line.
