# brother-ql-raster

The Brother QL-800 raster dialect: turns one-bit pages into the printer's job
bytes, and its 32-byte replies into common status. Spec:
[`PRN04`](../../../specs/PRN04-brother-ql-raster.md).

## Where it sits

Layer L4, a `StreamDialect` (`printer-dialect`). `print-session` drives it over
a `device-link`. No I/O. `no_std + alloc`.

## Usage

```rust
use brother_ql_raster::*;
use printer_dialect::StreamDialect;

let mut dialect = Ql800::new(ModelLimits::QL_800);
let mut reply = encode_status(&idle_status(62));
let framed = dialect.frame_status(&reply);
assert_eq!(framed.consumed, 32);
reply[8] = 0x01; // no media
assert!(!to_printer_status(&parse_status(&reply).unwrap(), &ModelLimits::QL_800).is_ready());
```

`QlGate` is the matching `ValidatorFactory`: `brother-ql-lang`'s validator,
which shares no code with this encoder.

## The numbers are passed in

`Ql800::new(model)` and `QlGate { model }` take a `ModelLimits`. A job's feed
margin is the one its medium states; an unknown one is refused. A model that
disagrees with the encoder's pin table takes no job.

## Verified on hardware, and not

Only the job *layout* for one page, one copy, cut each page, on 62 mm
continuous tape, and the idle reply, were observed on a printer
(`tests/golden.rs` holds them as literals). **Not** verified: this crate's own
encoder on a device, several pages or copies, `0C`, no-cut, high quality, other
widths and margins, error and cooling replies.

## Properties

Each passes as built and fails with one defect switched on in the encoder or
dialect (`src/property_tests.rs`, `src/flaws.rs`). The switches exist under
`cfg(test)` only (`tests/no_test_hooks.rs`). Sampled, not proved.

| ID | Property | Defect it rejects |
|---|---|---|
| QL-P1 | the decoded job is each page, padded, for every copy | unmirrored columns |
| QL-P2 | any output buffer sizes give the same bytes (DI-P1) | a row lost at a boundary |
| QL-P3 | 90-byte lines, margin pins white | ink on a margin pin |
| QL-P4 | declared line count equals the lines sent | unpadded count |
| QL-P5 | `parse_status(encode_status(s)) == s` | swapped error bytes |
| QL-P6 | every error value survives and is not ready (exhaustive) | masks unused bits |
| QL-P7 | only the final output page ends the job | every copy ends it |
| LG-P3 | every accepted job passes strict validation | pads one line short |
| QL-P8 | a failed encoder stays failed | forgets the failure |
| QL-P9 | a page with rows left over is never ended | cuts it short |
| QL-P10 | the feed margin is the medium's | the dialect's own |
| QL-P11 | pages x copies above the cap are refused | accepts them |
| QL-P12 | the gate counts raster lines | does not count |
| QL-P13 | no loaded width is claimed | reads it off the medium |
| QL-P14 | every tape, quality, cut and margin gives exactly the specified bytes | high quality never flagged |
| DI-P2 | chunked replies give the same frames | drops a partial one |
| DI-P5 | one query a round, none while printing | any phase |

## Fault matrix

No I/O of its own. Its inputs are the job source and reply bytes. Each row is
injected, asserted handled and recovered from in `tests/faults.rs`.

| Fault | Handling |
|---|---|
| cover open, no media, cutter jam | `Verdict::Error` with the reason; nothing more is sent |
| power off | `Verdict::Lost` |
| cooling | `Verdict::Extend`; the page completes |
| completion lost | the page is never counted and never sent again |
| completion doubled | counted once (it needs its own "printing") |
| junk or a cut-off reply | skipped; the next frame is read |
| page will not open, row fails, source ends early or panics | the encoder stays failed; a new job prints |
| page count changed, spare rows | `SpecChanged` (`src/property_tests.rs` for spare rows) |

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
| 190 | Integer Overflow to Buffer Boundary | tested | page sizes are bounded (696 x the model's most lines, pages x copies at most the model's cap) before arithmetic; line totals saturate in `u64`; `tests/hostile.rs`. No proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | tested | the job layout is checked by literal golden bytes and by an independently written validator (`tests/golden.rs`, `src/property_tests.rs`) |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | the encoder holds one row and one source; reply framing needs no buffer; fuzz allocation budget |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | every operation is linear in its input |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user at a time |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | no shared external resource is checked and then used |
| 502 | Deserialization of Untrusted Data | tested | reply bytes are parsed by `brother-ql-lang` after a length and header check; 20,000 fuzz cases |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | media, ticket options, resolution, size and copies are refused before any byte: `tests/hostile.rs` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | `as` casts narrow only values already bounded (column below 696, page below the model's cap); no lint enforces it |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | row lookup uses `get`; pin indices are bounded by the width table; `tests/fuzz_targets.rs` under `catch_unwind` |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` in `src/`; fuzz. Slice indexing is used and is not proved in bounds |
| 252 | Unchecked return value | tested | row source results are matched; clippy `-D warnings` |
| 345 | Insufficient verification of data authenticity (storage, peer) | **gap** | status replies are unauthenticated: a swapped or malicious device can claim ready, completed or any media |
| 835 | Loop with unreachable exit | tested | each turn of the encoder loop writes a command or breaks |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

## Tests

`src/property_tests.rs`, `tests/golden.rs`, `tests/faults.rs`,
`tests/hostile.rs`, `tests/fuzz_targets.rs` (10,000 encoder cases in release, 1,000 in debug),
`tests/conformance.rs` (the PRN03 kit and the model check),
`tests/no_test_hooks.rs`.
