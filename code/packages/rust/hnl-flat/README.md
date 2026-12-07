# hnl-flat (HNLF)

HNLF is the **canonical flat netlist format**: a flat, integer-indexed,
line-based text format for one synchronous gate-level circuit, with exactly one
valid byte spelling per netlist. The SHA-256 of the file therefore names the
design, and proofs, simulation and fabrication cite it as
`hnlf-sha256:<hex>`.

This crate is **slice 1** of issue #21039: the value model, the strict reader,
the canonical writer, the identity function and a small reference model of
the cycle semantics. The normative description is
[`code/specs/hnl-flat-format.md`](../../../specs/hnl-flat-format.md); this
README is about the code. It has no third-party dependencies (the only
dependency is the in-repo `coding_adventures_sha256`), no `unsafe`, and no
recursion.

## Where it fits

```
hnl-builder (Rust, trusted) --finish()--+
                                        +--> Netlist --from_netlist()--> FlatNetlist --write()--> HNLF bytes
HNL JSON (untrusted) --strict reader----+    (slice 2)                                                |
                                                                                                       |
     HNLF bytes --read()--> FlatNetlist --+--> hardware-vm::hnl simulator                              |
                                          +--> hnl-aig --> hw-proof (VER18)                            |
                                          +--> hnl-verilog --> Tiny Tapeout                            |
     identity(bytes) = hnlf-sha256:<hex>  <--------------------------------------------------------------+
```

Slice 1 is the box in the middle: `read`, `write`, `identity`, `Machine`.
Everything to its left (HNL JSON) and right (consumers) is a later slice.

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
use hnl_flat::{identity, read, write, Limits, Machine};

let bytes: &[u8] = b"hnlf 1 t 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc NOT 2\nend\n";

// Untrusted input: use the default policy (about 10x the largest planned chip).
let net = read(bytes, &Limits::default())?;
assert_eq!(net.cells.len(), 1);

// One spelling: the writer reproduces the input exactly.
assert_eq!(write(&net)?, bytes);

// The design identity cited by proofs and receipts.
println!("{}", identity(bytes)); // hnlf-sha256:<64 hex digits>

// The reference model of the cycle semantics (spec 1.5).
let m = Machine::new(&net)?;
assert_eq!(m.outputs(&[true]), [false]); // NOT 1 = 0
# Ok::<(), hnl_flat::HnlfError>(())
```

Raising a `Limits` field (up to `Limits::CEILING`, which `read` and `write`
enforce) widens the attack surface: every bound in the audit tables below
scales with the limits.

## Pending: from_netlist (slice 2)

Not in this slice, and deliberately absent from the API:

- the `hnl` cargo feature, `from_netlist(&Netlist)` and `to_netlist(&FlatNetlist)`
  (spec section 5), including the spec 5.3 properties (lock-step behaviour
  preservation, determinism under different `HashMap` insertion orders);
- the `hnl` round-trip integration test and the simulator-on-HNLF test of
  spec section 7.

They depend on an unmerged branch of `gate-netlist-format`. The core crate has
no dependency on it, so slice 2 adds a feature and nothing else.
Also pending from spec section 7: the `q_eff` table "in the simulator and the
AIG importer" (the AIG importer does not exist yet; this crate's `Machine` is
tested row by row in `tests/semantics.rs`).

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
| Line coverage (`src/`) | 99.82% (1,124 lines, 2 missed: the `InputTooLarge` output-size path of `write`, which only the ignored release test reaches, and the `?` on a `fmt` write in `Display`) |
| Branch coverage (`src/`) | 99.54% (218 branches, 1 missed: the same output-size branch of `write`) |
| Function coverage | 100% |
| `cargo clippy -p hnl-flat --all-targets -- -D warnings` | clean |
| `cargo fmt -p hnl-flat --check` | clean |
| `#![forbid(unsafe_code)]` | yes (lib.rs); analyzer `unsafe_code=absent` |
| Capability analyzer, `--check-module`, `--verify-cert effect_certificate.json` | pass (no capabilities; label `proved`) |
| Tests | 148: 144 integration tests in 10 files (2 of them `#[ignore]`, release-only) and 4 doctests; all pass in debug and release |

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
| rust.unsafe-in-dependency-closure | pending: dependency-closure analyzer scan (LGE-RUST-HARDEN) | the analyzer prints `unanalyzed_dependencies=1` | the closure is `coding_adventures_sha256` and its dependency `coding_adventures_zeroize`; `zeroize` contains `unsafe` (volatile writes) and is checked by its own package CI, not by this crate's analyzer run |
| rust.panic-as-error-model | attacked: tested | `roundtrip_fuzz::byte_mutation_fuzz_never_panics_and_accepted_inputs_round_trip`, `random_garbage_never_panics` | rejection is always `Err(HnlfError)`; the fuzzers run `read` under `catch_unwind` and fail on any panic |
| rust.panic-reason-conflation | attacked: tested | every `expect(..., Kind, line)` in `hostile_*` | a closed `ErrorKind` enum; no path uses a panic to mean "invalid input" |
| rust.arithmetic-overflow-profile | attacked: tested | `hostile_header_lies::ten_digit_counts_never_overflow` (runs in debug and release: BUILD runs both) | all header arithmetic is `u64` on values below 2^34; no shifts on input-derived amounts |
| rust.lossy-as-casts | attacked: tested | as 704 | casts are listed in the audit table; each is preceded by a range check |
| rust.indexing-and-slicing-panics | attacked: tested | `roundtrip_fuzz::every_single_byte_substitution_of_the_counter_is_handled`, `every_prefix_and_every_single_byte_deletion_of_the_counter_is_handled` | slice bounds come from `position`/length checks; array indices are ids already compared with `T` |
| rust.allocation-size-and-failure-abort | attacked: tested | `hostile_header_lies::*` (counting allocator: at most 2 KiB for a lying header; at most 16 x input for a lying body) | the size check precedes every sized allocation; the writer's output buffer is capped by a per-line size check |
| rust.counter-reset-not-validated | not applicable | none | the crate has no counter; R/S pins are validated as state-independent ids (`hostile_structure::reset_reading_a_flop_or_a_cell_that_reads_a_flop`) |
| rust.public-state-fields | attacked: tested | `writer_limits::refuses_*`, `roundtrip_fuzz::writer_and_reader_agree_on_validity` | `FlatNetlist` fields are public by spec (1.8), so `write`, `validate` and `Machine::new` re-check every invariant and refuse an invalid value |
| rust.build-script-and-proc-macro-supply-chain | not applicable | none | no `build.rs`, no proc macros, no third-party crates |
| rust.dependency-lock-and-advisories | not applicable | none | zero third-party dependencies; BUILD uses `--locked`; `Cargo.lock` is committed |
| rust.feature-flag-behaviour-change | not applicable | none | no features in slice 1; the slice-2 `hnl` feature must only add items |
| rust.toolchain-and-msrv-pin | pending: declare `rust-version` (repo-wide LGE-RUST-HARDEN) | none | CI pins the toolchain (`mise.toml`); this crate does not declare an MSRV |
| rust.profile-dependent-behaviour | attacked: tested | BUILD runs debug and `--release`; fuzzers run unchanged in both | no `debug_assert!` guards a safety property; no `overflow-checks`-dependent arithmetic |

Summary: 6 `excluded (analyzer)`, 20 `attacked: tested`, 16 `not applicable`,
2 `pending`.

## Loop and allocation audit

Lesson: every loop and every allocation sized by input must be listed with its
bound. `bytes` is the input length; `PI PO IB OB F C N` are the header counts
(already limited, and bounded by `bytes` through the size check);
`K = PI + PO + N` is the number of names.

### Reader (`src/read.rs`, `src/lex.rs`, `src/sort.rs`)

| Site | Loop / allocation | Bound |
|---|---|---|
| header window | scan for `\n` | at most 352 bytes |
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
| header lie: huge counts, tiny file (ceiling) | read (rejects) | 0.0 MB | 0 ms | 0.0 MB | 2 MB |
| header lie: 4M cells, tiny file (ceiling) | read (rejects) | 0.0 MB | 0 ms | 0.0 MB | 2 MB |
| header lie: 10-digit counts | read (rejects) | 0.0 MB | 0 ms | 0.0 MB | 2 MB |
| header lie: PI > IB | read (rejects) | 0.0 MB | 0 ms | 0.0 MB | 2 MB |
| header lie: 64 MiB with no newline | read (rejects) | 67.1 MB | 0 ms | 0.0 MB | 68 MB |
| header lie: 64 MiB + 1 (over max_bytes) | read (rejects) | 67.1 MB | 0 ms | 0.0 MB | 68 MB |

How to read it:

- **Default limits** (the reader policy): the largest realistic file (4 MB:
  100,000 flops, 100,000 cells, 40,000 symbols) reads in about 20 ms using
  about 9 MB of heap. Well inside the bar.
- **Hard ceilings**: the largest file near every ceiling (64 MiB: 1,048,576
  input bits and flops, 2,000,000 cells, 700,000 symbols) reads in about
  0.35 s with about 138 MB of heap above the input. The "RSS" figures of 270
  and 328 MB are the harness holding the 64 MB input, the value and (for the
  write row) the 67 MB output at once; the reader on its own needs the input
  plus the 138 MB value, about 202 MB. That is inside the 256 MB bar, but the
  value model's per-cell `Vec` and per-name `String` are the cost (Known LOW
  findings).
- **Max names for the sort**: 131,072 names of 256 bytes (the maximum port
  count in both directions) sort in about 0.1 s; 1,200,000 symbols sort
  within the 0.3 s read.
- **Max output bits**: `ceiling_bits` (1,048,576 input bits and as many
  output ids) takes about 20 ms and 4 MB of heap, because bits are only
  stored for outputs and inputs are never materialised.
- **Header lies**: every rejection is microseconds and allocates nothing
  (`hostile_header_lies` asserts at most 2 KiB with a counting allocator).

## Known LOW findings

1. **Spec arithmetic: the 352-byte header window.** The spec derives 352 by
   counting eight integers; the header has seven (PI IB PO OB F C N), so the
   longest legal header is 341 bytes. The reader uses the spec's 352 window as
   written. The only effect is that a line of 342..352 bytes is rejected as
   `TrailingToken` rather than `HeaderTooLong`.
   (`observed::observed_the_352_byte_header_window_is_looser_than_the_longest_header`)
2. **Deferred diagnostics rescan the input.** The clock check, the reset check
   and the duplicate-name checks know their line from the counts; the byte
   offset is recovered by one scan of the input on the error path only. The
   success path never does it, and the offset is the start of the line, not
   of the token. (`observed::observed_deferred_errors_report_the_start_of_the_offending_line`)
3. **Memory per cell and per name.** The value model follows spec 1.8 (a list
   of ids per cell, a string per name), which costs about 48 bytes per cell
   and about 56 per symbol on the heap. At the ceilings that is about 138 MB
   (table above). A packed representation would be a model change, not a
   reader change; not done in slice 1.
4. **The writer can overshoot `max_bytes` by one line** before it reports
   `InputTooLarge`, so its buffer can briefly hold up to 64 MiB plus about
   0.5 MiB.
5. **The writer accepts what only a ceiling-configured reader accepts.** A
   symbol bit between 4096 and 65535 is valid for the writer (ceiling) but is
   rejected by `Limits::default()` (reader policy).
   (`observed::observed_the_writer_accepts_a_symbol_bit_the_default_reader_refuses`)
6. **Dependency closure.** `coding_adventures_sha256` depends on
   `coding_adventures_zeroize`, which contains `unsafe`. It is outside this
   crate's `forbid(unsafe_code)` and this crate's analyzer run (the analyzer
   reports `unanalyzed_dependencies=1`). Closure: the repo-wide dependency
   closure scan (LGE-RUST-HARDEN).
7. **`Machine` is a reference, not a simulator.** It allocates `O(T)` per
   call. Consumers that need speed implement spec 1.5 themselves and compare
   against it.
8. **The sort is hand-written.** The standard library's sorts are recursive
   inside (bounded depth); to keep "no recursion anywhere" literally true
   the crate uses its own bottom-up merge sort (`src/sort.rs`). It is
   tested on a 64 KiB stack at the default maximum symbol count.
9. **Symbols on cell ids are valid.** A consumer resolving state through
   symbols must check the id is a flop id (spec 1.7).
   (`observed::observed_a_symbol_may_name_a_cell_which_is_a_wire_not_state`)

## Spec questions

None of these changed behaviour; each reading is the conservative one and has
a pinning test.

- **Header window** (finding 1 above): 352 vs the true 341.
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
