# printer-dialect

The contract every byte-stream printer language implements: encode a job, frame
and interpret replies, and say what a second-opinion validator must find. Spec:
[`PRN03`](../../../specs/PRN03-printer-dialect.md), with the validator seam of
[`PRN26`](../../../specs/PRN26-printer-language-parsers.md).

## Where it sits

Layer L4, between `printer-model` and `print-session`. Pure: no I/O, no clock,
no link. `no_std + alloc`.

## Testing a dialect

With the `testing` feature:

- `testing::conformance::check_dialect` is the kit every dialect must pass:
  DI-P1 to DI-P7, reply meanings, completion, model, refusals, the gate and a
  page that fails part way through the job or its second copy. Its module documentation has the table; `tests/conformance.rs`
  shows a fixture and one broken dialect per check that the kit rejects.
- `testing::toy` is `ToyDialect`, a tiny fully specified printer language
  (PRN03) with a configurable status model, its gate and a reply builder.
- `testing::FaultyDialect` wraps any dialect and makes its encoder fail
  (source error, changed page) or lie (flipped bit, dropped byte). Handling and
  recovery are asserted in `tests/toy.rs`, on the first call and mid-job.

A `Report` also says whether the reply came from the expected model
(`ModelMatch`); the session refuses a job for any other.

Coverage: see `cargo llvm-cov --branch -p printer-dialect`. No machine proof: `not-yet-provable` for a trait crate.

## Properties

DI-P1 to DI-P9 of PRN03 are shown on the toy (the kit runs DI-P1 to DI-P7 on
every dialect; DI-P8's line count and DI-P9 are toy-only), each with a defect
that falsifies it (`src/property_tests.rs`; the switches exist under `cfg(test)` only, and
`tests/no_test_hooks.rs` holds that). `tests/hostile.rs` has the hostile inputs
and `tests/toy.rs` a 10,000-case fuzz of replies and job bytes.

A failed encoder never resumes and a finished one never writes again (DI-P6).
Every dialect must also say `completion_needs_busy` (no default), report no
completion its status model does not claim, and leave `loaded_width_mm` to the
engine, which has the device's report.

Whether a job whose outcome is unknown may be printed again is not decided
here: that latch is the print driver's (`printer-model`, PRN02).

## Weakness matrix

One row per class of `weakness-registry-v2.json` (VER15, VER15a), Rust.

* **excluded**: cannot happen by construction, for this crate's own code. The
  analyzer does not analyze dependencies (VER08a G-1); in-repo exclusions are
  not inherited here.
* **tested**: applies; attack-pattern tests, fuzzing and a written argument.
  This is **not** the registry's proof floor: no machine proof exists, so under
  VER15 section 4 each such row is an unapproved exemption, not `discharged`.
* **gap**: applies and is not dealt with here.

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 416 | Use After Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 787 | Out-of-bounds Write | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 125 | Out-of-bounds Read | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 415 | Double Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 476 | NULL Pointer Dereference | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 190 | Integer Overflow to Buffer Boundary | excluded | no arithmetic in the library; the test helpers use saturating subtraction |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | no output in any language is produced |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | excluded | no input is stored or parsed by the library (the `testing` helpers are bounded to a million calls) |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | excluded | no recursion |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | excluded | no algorithm |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user at a time |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | no shared external resource is checked and then used |
| 502 | Deserialization of Untrusted Data | excluded | nothing is deserialized |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | excluded | no input: a trait and plain data |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | excluded | no casts |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | excluded | no indexing outside the `testing` fakes |
| 248 | Uncaught exception / reachable panic (and 617) | excluded | no code paths in the library; `testing::frame_all` asserts on purpose |
| 252 | Unchecked return value | excluded | no calls |
| 345 | Insufficient verification of data authenticity (storage, peer) | **gap** | the contract has no notion of an authenticated reply: any well-formed reply is believed |
| 835 | Loop with unreachable exit | tested | the only loops are in `testing` and are bounded |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.
