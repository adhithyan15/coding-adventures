# brother-ql-lang

The Brother QL raster language: command table, strict job validator, typed jobs
with a canonical writer, a printer-side decoder and the status reply, on
[`command-stream`](../command-stream). Specs:
[PRN26](../../../specs/PRN26-printer-language-parsers.md),
[PRN04](../../../specs/PRN04-brother-ql-raster.md).

It shares nothing with any encoder, so it checks them independently. Only 62 mm
continuous, one page, has been verified on a QL-800; other widths, `0C` and
error replies follow the reference.

## Where it sits

Between an encoder for a label printer and the link. Encoders do not depend on
it: it is the second opinion on what they wrote. A fake printer uses its decoder.
It opens nothing and declares no capabilities.

## Usage

Validate a job before it is sent. The model's numbers are always passed in:

```rust
use brother_ql_lang::{Expectations, Loaded, ModelLimits, QlValidator};
use command_stream::validate::JobValidator;

let mut validator = QlValidator::new(Expectations {
    model: ModelLimits::QL_800,
    loaded: Some(Loaded::continuous(62)),
    pages: 1,
});
assert!(validator.push(b"not a job").is_err());
validator.reset();
```

Read a job as a tree, write it back, and see what a printer makes of it:

```rust
use brother_ql_lang::{DecodedEvent, Job, ModelLimits, Page, PrintInfo, QlDecoder};

let model = ModelLimits::QL_800;
let info = PrintInfo { valid: 0x86, media: 0x0A, width_mm: 62, length_mm: 0 };
let page = Page {
    info,
    various: 0x40,
    cut_every: Some(1),
    expanded: 0x08,
    margin: 35,
    lines: vec![vec![0; 90]; 150],
};
let job = Job { invalidate: 400, pages: vec![page] };
let bytes = job.write(&model).unwrap();
assert_eq!(Job::parse(&bytes, &model).unwrap(), job);

let mut printer = QlDecoder::new(model);
let events = printer.push(&bytes).unwrap();
printer.finish().unwrap();
assert!(matches!(events.last(), Some(DecodedEvent::Page(p)) if p.height() == 150));
```

The writer is for tests and tools; an encoder that used it would no longer be
independently checked.

Capture analysis:

```text
cargo run -p brother-ql-lang --example decode -- capture.bin
```

## Limits and refusals

| Who | Holds at most | On bad input |
|---|---|---|
| `QlValidator` | one command and a few counters | `ValidationError` (rule id, offset), sticky until `reset` |
| `Job::parse` | the job given to it, which it copies | the same errors |
| `QlDecoder` | one command and one page of the model's `max_lines` | `PushError` (the events before the fault, then offset and kind), sticky until `reset` |

A `ModelLimits` that contradicts itself is refused by all of them.

A decoder call returns events in proportion to its input, so a caller that wants
a bound on them passes bounded chunks.

## Properties and tests

LG-P1, P2, P4, P5 and QL-P1, P2, P8, P9, P10 are in `src/properties.rs`, each
with a defect that only the unit tests can switch on (`tests/no_test_hooks.rs`
checks that). `tests/`: `rules.rs` (one negative job per rule), `golden.rs`
(hardware jobs), `hostile.rs`, `sweep.rs` (random models against
random command streams), `fuzz_targets.rs` (five targets, 10,000 cases
each in debug and 100,000 in release), `properties.rs`.

## Fixtures

`tests/fixtures/*.bin` are two "Hello World" jobs a QL-800 printed on
2026-12-23 (one through CUPS, one over IOKit). They hold no identifiers.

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
| 190 | Integer Overflow to Buffer Boundary | discharged (tested): arithmetic lint denied; line count is read as u32 into u64 and counted with saturation; `rules::cases` count and line-limit rows |
| 78 | OS Command Injection | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 89 | SQL Injection | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 22 | Path Traversal | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 79 | Cross-Site Scripting (XSS) | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 94 | Code Injection / Eval | excluded: compiled Rust, no eval; schemas are `const` data, never built from input |
| 116 | Improper Output Encoding | excluded: the crate writes no output protocol |
| 117 | Log Injection | discharged (tested): `ValidationError` holds offsets and rule ids; listings show payload length only (`golden::the_listing_names_the_commands_and_hides_the_raster`) |
| 400 | Uncontrolled Resource Consumption | discharged (tested): commands at most 272 bytes, one buffered; a line past the declared count is refused as it arrives (`a_page_that_never_ends_stops_at_the_line_limit`); the decoder refuses a line past the declared count (QL-P8); fuzz heap budget |
| 409 | Decompression Bomb | excluded: nothing is decompressed |
| 674 | Uncontrolled Recursion | excluded: no recursion |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded: no regular expressions |
| 407 | Inefficient Algorithmic Complexity | discharged (argued): constant work per byte; 15-row table |
| 208 | Observable Timing Discrepancy | excluded: no secret operands |
| 330 | Use of Insufficiently Random Values | excluded: no cryptography, keys or randomness |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded: no cryptography, keys or randomness |
| 326 | Inadequate Encryption Strength | excluded: no cryptography, keys or randomness |
| 362 | Concurrent Execution Race Condition | excluded: no threads, no shared mutable state (parsers need `&mut`; tables are immutable) |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 502 | Deserialization of Untrusted Data | discharged (tested): status is 32 fixed bytes, job bytes become table rows and typed fields only |
| 1321 | Prototype Pollution | excluded: Rust has no prototype chain |
| 20 | Improper Input Validation | discharged (tested): QL-V1..V11 each have a negative job one edit from a good one; every single-byte edit of the job frame (`single_byte_edits_of_the_job_frame`) |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | discharged (tested): as the engine; field indices are pinned by the golden and rule tests |
| 704 | Incorrect Type Conversion or Cast | discharged (tested): `as_conversions` denied; width and length narrowed with `try_from` |

### Parser-specific threats

| Threat | Status: discharged (tested) |
|---|---|
| CWE-129 / 191 / 248 / 617 | same lints as the engine; print area tested for every width and pin |
| CWE-770 / 835 | the job is never held; the status framer consumes at least one byte on rejection (`status_framing_always_makes_progress`) |
| CWE-1284 line and page counts | QL-V2, V4, V8 negative jobs |
| Parser differential | validator written independently of any encoder; hardware jobs parse and re-write identically; chunked and one-shot give the same error. an encoder crate is checked against it in that crate |

### Gaps (open, stated)

- Nothing is proved. VER15 sets `proved` or `bounded(k)` floors; every
  "discharged" above is tested or argued evidence, so a release report would
  compute exemptions for those rows. No assurance report is generated yet.
- The validator, status parser, lenient reading, `Job::parse` with the writer,
  and the decoder are fuzzed. Fuzzing is seeded mutation with a coarse coverage
  signal, not instrumented coverage-guided fuzzing.
- LG-P3 (every encoder output passes) is not discharged here: it needs an
  encoder and is owed by the encoder's crate (PRN04, divergence note).
- The analyzer reads one package's own sources and skips `tests/` and
  `examples/`; a path dependency is covered only by its own BUILD.
- The Rust standard library and compiler are assumed correct. Allocation
  failure aborts.
