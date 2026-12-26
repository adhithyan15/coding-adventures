# print-raster

The one pixel type between content and printer languages: a page in memory
(`Raster`) or one row at a time (`RowSource`). Spec:
[`PRN01`](../../../specs/PRN01-print-raster-and-paint-vm-raster.md), part A.

## Where it sits

Layer L5: below content rendering, above printer languages. It knows pixels
and resolution, nothing about text, media or devices. `no_std + alloc`.

## Usage

```rust
use print_raster::*;

let mut page = Raster::new(RasterSpec::mono(696, 150, 300), RasterLimits::DEFAULT).unwrap();
page.fill_rect(10, 10, 2, 100, Pixel::Mono(true)).unwrap(); // one bar
let mut rows = page.rows();
let mut row = [0; 87];
assert!(rows.next_row(&mut row).unwrap());
```

## What is built

`Mono1`. Other layouts can be described but not allocated
(`UnsupportedLayout`). Conversions, rotation and scaling are not built.

## Properties

| ID | Property | Mutants it rejects | Evidence |
|---|---|---|---|
| RA-P1 | a set dot is that bit, MSB first; off the page nothing changes | LSB-first packing; `x == width` accepted | tested (E3, E4) |
| RA-P2 | padding bits stay 0 after any sequence of fills | fills whole end bytes | tested (E3, E4) |
| RA-P3 | `fill_rect` equals the per-dot loop | off-by-one right edge | tested (E3, E4) |
| RA-P4 | `blit` equals the loop for any signed offset, both operations | sign of the offset lost; `Mark` replaces | tested (E3, E4) |
| RA-P5 | `collect(rows())` is the identity | source stops early or repeats; `collect` skips the last row | tested (E3, E4) |
| RA-P6 | a constructor errs or holds `row bytes x height` | 32-bit multiply; long data accepted | tested (E3, E4) |

For RA-P1 to RA-P4 each mutant is one changed line in a test-local copy of the
drawing code, and the unchanged copy must pass the same property. RA-P5
(`collect`) and RA-P6 (sizes) use **stand-in models**, not copies of the crate's
code: a hand-written row source and read loop for RA-P5, and separate size
arithmetic for RA-P6. RA-P7..P9 are for operations not
built yet. `span_mask` is checked exhaustively (`tests/hostile.rs`); it is a
Warrant candidate, not proved.

## Fault matrix

The only injectable dependency is the row producer (`ScriptedRows`, feature
`testing`). `tests/hostile.rs`, `row_fault_matrix`.

| Fault | Handling | Recovery |
|---|---|---|
| producer error mid-page | `Producer` | a new source |
| producer ends early | `EndedEarly`, never a short page | a new source |
| row with padding bits set | `PaddingBitsSet` | a new source |
| producer has more rows than declared | `TooManyRows`, after one extra call; an error on that call is returned | fix the producer |
| spec height disagrees with rows | `EndedEarly` or `TooManyRows` | fix the producer |
| spec width disagrees, different row bytes | `RowBuffer` (the fake) | fix the producer |
| spec narrower than rows, same row bytes | `PaddingBitsSet` if a dot is marked past the claimed width; otherwise **not detected** | fix the producer |
| spec wider than rows, same row bytes | **not detected** (the extra dots read white) | fix the producer |

A source 0 dots wide is not asked for rows, so none of these apply to it.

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
| 190 | Integer Overflow to Buffer Boundary | tested | sizes are computed in `u64` with saturation before allocation; clipping saturates for `i64::MIN`/`u64::MAX`; RA-P6, `tests/hostile.rs`, fuzz. No proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | no output in any language is produced |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | `RasterLimits` bounds width, height and bytes before `try_reserve_exact`; drawing loops depend on the clipped area only; `collect` calls its source once per declared row and once more, at most `max_height + 1`, and not at all for a 0-wide page |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | drawing is linear in the clipped area |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user at a time |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | no shared external resource is checked and then used |
| 502 | Deserialization of Untrusted Data | tested | `from_rows` takes untrusted bytes and checks length and padding; `tests/fuzz_targets.rs` |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | resolution, plane count, data length, padding and row buffer length are checked: `tests/hostile.rs` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | `as` casts only widen or narrow values already clipped to the page size; no lint enforces it |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | every index comes from `locate` or a clipped range; `tests/fuzz_targets.rs` under `catch_unwind` |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` outside tests; 20,000-case fuzz. Slice indexing is used and is not proved in bounds |
| 252 | Unchecked return value | tested | row source results are propagated; clippy `-D warnings` |
| 345 | Insufficient verification of data authenticity (storage, peer) | excluded | no storage or peer |
| 835 | Loop with unreachable exit | tested | all loops are over ranges bounded by the page |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

## Tests

`tests/properties.rs`, `tests/hostile.rs` and `tests/fuzz_targets.rs`
(`fuzz_from_rows` and `fuzz_ops`, 20,000 cases each, bounded input).

Measured 2026-12-25 with `cargo llvm-cov --branch` (nightly): 97.6% of lines,
95.6% of branches. What is missed is unreachable while `Mono1` is the only
layout that can be built (`blit`'s layout check), a defensive `else` in `blit`, or the refusal of
`collect`'s one-row scratch buffer. `BUILD` does not enforce a coverage floor.

`BUILD` also compiles the crate for `thumbv7em-none-eabihf`, which has no
`std`.
