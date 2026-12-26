# command-stream

A parser, validator and encoder for binary formats, driven by `const` tables.
Spec: [`BIN00-command-stream.md`](../../../specs/BIN00-command-stream.md).

## Where it sits

Under every binary format reader: `brother-ql-lang` and `usb-wire` today. No
dependencies, `no_std + alloc` (the BUILD compiles it for a target without
std), no capabilities, no `unsafe`.

## Modules

| Module | For |
|---|---|
| `record` | fixed and length-dependent layouts: endianness, bit fields, enums, reserved, byte runs, arrays, field equalities |
| `stream` | prefix-dispatched commands, push parsing of chunks, strict and lenient |
| `order` | which command may follow which, with counters |
| `tlv` | length-prefixed record trees and containers |
| `validate` | the `JobValidator` shape drivers consume |
| `testing` | `FaultingValidator`, a validator that fails on demand (feature `testing`) |
| `listing` | size-capped decode listings |

## Usage

```rust
use command_stream::record::{Check, Field, Len, Record};
use command_stream::stream::{Command, Limits, Mode, Payload, StreamParser, Table};

const N: Record = Record { name: "n", fields: &[Field::u8("n", Check::Any)], rules: &[] };
static TABLE: Table = Table { commands: &[
    Command { id: 1, name: "Line", prefix: b"L", fields: &N, payload: Payload::FromField(0) },
] };

let mut parser = StreamParser::new(&TABLE, Mode::Strict, Limits::DEFAULT);
parser.parse_all::<command_stream::Error>(b"L\x02hi", &mut |event| {
    // one call per command
    Ok(())
}).unwrap();
```

A table should be checked by a test (`Table::check`, `Record::check`,
`Order::check`, `TlvSchema::check`).

## What a decoder still has to do

`Mode::Strict` judges syntax and field values only. A decoder that accepts or
refuses a job must also run `order::Machine::step` on every command, require
`is_complete` at the end, enforce the format's preamble, and act on nothing
until `StreamParser::finish` has succeeded: events arrive before the rest of
the input has been judged. `Mode::Lenient` is for listings and capture
analysis; its output must never authorise sending.

## Testing a consumer of a validator

With the `testing` feature, `testing::FaultingValidator` wraps any
`JobValidator` and injects `Reject`, `RejectAfter { bytes }` or
`AcceptEverything` on `ForJob`, `Push` or `Finish`. The fault source is any
`FnMut(ValidatorOp) -> Option<ValidatorEffect>`, so a seeded fault script plugs
in as a closure.

## Tests

`tests/engine.rs`, `properties.rs` (PRN26 CS-P1 to CS-P5, with mutants that
must fail), `validator_faults.rs` (inject, handle, recover), `hostile.rs`,
`fault_matrix.rs` (inject, typed error, reset, clean input succeeds),
`fuzz_targets.rs` (stream, record, tree, and a stream target with inputs up to
64 KiB; heap budget; release runs ten times the debug count), `regressions.rs`
(faults found in review). `shapes.rs` reaches the schema features the toy language
does not. Line coverage is 98% (`cargo llvm-cov`, measured by hand; the BUILD
does not gate it).

## Weakness matrix

One row for each class of weakness registry v2
([VER15](../../../specs/VER15-weakness-registry.md),
[VER15a](../../../specs/VER15a-weakness-registry-v2-and-lane-matrices.md)).

| CWE | Class | Status and evidence |
|---|---|---|
| 416 | Use After Free | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 787 | Out-of-bounds Write | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 125 | Out-of-bounds Read | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 415 | Double Free | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 476 | NULL Pointer Dereference | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 190 | Integer Overflow to Buffer Boundary | discharged (tested): `arithmetic_side_effects` denied, so lengths, offsets and products use checked or saturating operations; `hostile::a_huge_product_is_refused`, `a_huge_declared_length_is_refused_at_the_header`; fuzz `record` passes base offset `u64::MAX` |
| 78 | OS Command Injection | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 89 | SQL Injection | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 22 | Path Traversal | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 79 | Cross-Site Scripting (XSS) | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 94 | Code Injection / Eval | excluded: compiled Rust, no eval; schemas are `const` data, never built from input |
| 116 | Improper Output Encoding | discharged (tested): encoders refuse values that do not fit their field, payloads containing a terminator, and inconsistent counts (`engine::encode_refuses_*`); round trip fuzzed |
| 117 | Log Injection | discharged (tested): errors and listings hold static names and numbers only, never input bytes (`engine::record_round_trip_and_listing`) |
| 400 | Uncontrolled Resource Consumption | discharged (tested): `Limits`, `max_nodes`, `max_depth`, `MAX_ITEMS`, capped `Listing`; steps checked at most `3n+8` on every run; heap budget in all fuzz targets |
| 409 | Decompression Bomb | excluded: nothing is decompressed |
| 674 | Uncontrolled Recursion | discharged (by construction and tested): no function recurses; array items are flat (`Record::check`); containers use a bounded stack (`containers_nest_without_recursion_and_have_a_depth_limit`) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded: no regular expressions |
| 407 | Inefficient Algorithmic Complexity | discharged (argued): no hashing or sorting; tree rules are quadratic over at most `max_nodes` (64 to 256) records; a lenient `Until` command rescans at most its `max` per byte |
| 208 | Observable Timing Discrepancy | excluded: no secret operands |
| 330 | Use of Insufficiently Random Values | excluded: no cryptography, keys or randomness |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded: no cryptography, keys or randomness |
| 326 | Inadequate Encryption Strength | excluded: no cryptography, keys or randomness |
| 362 | Concurrent Execution Race Condition | excluded: no threads, no shared mutable state (parsers need `&mut`; tables are immutable) |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 502 | Deserialization of Untrusted Data | discharged (tested): bytes become integers and borrowed slices only; no type is chosen by input beyond the const table |
| 1321 | Prototype Pollution | excluded: Rust has no prototype chain |
| 20 | Improper Input Validation | discharged (tested): every field has a `Check`; all 256 values per check kind (`integers_and_checks_exhaustively`); truncation at every byte; all first bytes; fuzz `stream`, `record`, `tree` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | discharged (tested): `Value` is a tagged enum; a wrong variant is `None` or `BadInput` (`encode_refuses_values_that_do_not_fit`) |
| 704 | Incorrect Type Conversion or Cast | discharged (tested): `as_conversions` denied; integers narrow through `try_from`; over-wide values refused on encode |

### Parser-specific threats

| Threat | Status: discharged (tested) |
|---|---|
| CWE-129 index from input | `indexing_slicing` denied: every access is `get`; all-first-bytes and truncation tests |
| CWE-191 underflow | arithmetic lint denied; subtractions are `saturating_sub` or `checked_sub` |
| CWE-248 / 617 reachable panic | `unwrap_used`, `expect_used`, `panic` denied; every fuzz case runs under `catch_unwind`, debug (overflow checks) and release |
| CWE-770 allocation from a declared size | payload limit judged from the header; array counts compared with bytes present before allocating (`array_counts_are_not_trusted`) |
| CWE-835 loop without progress | records shorter than their header are `BadLength`; each parser step consumes a byte or asks for more (`steps` bound) |
| CWE-1284 / 1286 quantity and syntax | `Check`, `Rule`, `TreeRule`, `Order` counters; each has a rejecting test |
| Parser differential | strict and lenient are one code path and agree on accepted input; accepted input re-encodes byte for byte; chunking never changes results (E3 with mutants that fail) |
| CWE-400 output amplification | `Listing` has a hard cap (`listing_amplification_is_bounded`) |

### Gaps (open, stated)

- Nothing is proved. VER15 sets `proved` or `bounded(k)` floors; every
  "discharged" above is tested or argued evidence, so a release report would
  compute exemptions for those rows. No assurance report is generated yet.
- Fuzzing is seeded mutation with a coarse coverage signal (input length and
  first byte), not instrumented coverage-guided fuzzing.
- The analyzer reads one package's own sources and skips `tests/` and
  `examples/`; a path dependency is covered only by its own BUILD.
- The Rust standard library and compiler are assumed correct. Allocation
  failure aborts.
