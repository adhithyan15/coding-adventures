# print-media

What is printed **on**. Spec:
[`PRN06-print-media.md`](../../../specs/PRN06-print-media.md).

## Where it sits

```text
 layout ─┐
 planner ├──▶ print-media ◀── drivers (which fill in ResolvedMedia)
 pool ───┘
```

No pixels and no device commands. `no_std + alloc`, no dependencies, no
capabilities.

## Usage

```rust
use print_media::{parse_pwg_name, standard, Hmm, MediaRequest};

let (_, width, length) = parse_pwg_name("na_letter_8.5x11in").unwrap();
assert_eq!((width, length), (Hmm(21590), Hmm(27940)));
assert_eq!(width.to_px(300), Ok(2550));

let roll = standard::continuous_roll(Hmm(6200), Hmm(1270), Hmm(100_000));
assert!(MediaRequest::Size { width: Hmm(6200), length: None }.matches(&roll));
```

## Properties

Evidence labels: **sampled** = seeded random cases; **not proved** = none of
these is a formal proof. The specification's Warrant candidates (`to_px`, the
insets, the margin checks) are `not-yet-provable`.

| ID | Property | Mutant | Evidence |
|---|---|---|---|
| ME-P1 | `to_px` is the exact value rounded half up | truncates | sampled |
| ME-P2 | `from_px(to_px(h))` is within one device pixel | inch of 254 | sampled |
| ME-P3 | safe area inside printable inside the box; insets equal on opposite sides | inset on one side | sampled |
| ME-P4 | safe-area corners are on the ellipse or rounded label | rounds outward | sampled |
| ME-P5 | `validate` accepts exactly the stated rules | margins may fill the size | sampled |
| ME-P6 | a formatted PWG size parses back | inches read as mm | sampled |
| ME-P7 | a medium matches its own `Exact`, `Named` and `Size` | tolerance on width only | sampled |

`tests/exhaustive.rs` also tries `to_px` (8 resolutions), both insets and the
margin checks on every value up to 1 m. That is exhaustive within the bound and
not a proof beyond it.

## Coverage (measured, **ungated**)

Measured on `src/` with `cargo llvm-cov -p print-media --summary-only`, on the
source of the change that added `ResolvedMedia::validate`:

* lines 98.76% (318 of 322), Rust 1.100.0;
* branches 94.44% (85 of 90), with `--branch` on a nightly toolchain. This is
  below the 95% target.

Nothing in `BUILD` enforces either figure.

## Faults

There is no collaborator to fail and so no fake: the crate only computes. What
can be wrong is its input, which `tests/hostile.rs` and `tests/fuzz_targets.rs`
cover: each bad value gives a typed `MediaError`, and nothing is retained
between calls, so the next call is unaffected.

## Weakness matrix

One row per class of `weakness-registry-v2.json` (VER15, VER15a), Rust.

* **excluded**: cannot happen by construction, for this crate's own code. The
  analyzer does not analyze dependencies (VER08a G-1); the in-repo ones also
  forbid `unsafe` but their exclusions are not inherited here.
* **tested**: applies; attack-pattern tests, fuzzing and the written argument.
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
| 190 | Integer Overflow to Buffer Boundary | tested | all sums and products of `Hmm` are widened to `u64` or saturate; subtractions follow validation; `tests/hostile.rs`, `tests/fuzz_targets.rs`. No overflow proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | nothing is serialized |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | names and tables are fixed-bound; the PWG parser is linear and caps name length. `tests/hostile.rs`, `tests/fuzz_targets.rs` (allocation budget). No bounded-step proof: below the registry floor |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | linear over fixed tables and bounded names |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | pure functions over values |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | pure functions over values |
| 502 | Deserialization of Untrusted Data | tested | one typed parser (PWG self-describing names); arbitrary strings in `tests/fuzz_targets.rs` |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | sizes, margins, radii, outlines and names are validated; `tests/hostile.rs`, `tests/rules.rs`, mutants in `property_tests.rs` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | every `as u32` follows a bound shown in the adjacent comment or computation; no lint enforces it |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | excluded | no indexing by caller values |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` outside tests; `tests/fuzz_targets.rs` under `catch_unwind` |
| 252 | Unchecked return value | tested | validators return `Result`; clippy `-D warnings` |
| 345 | Insufficient verification of data authenticity (storage, peer) | excluded | no storage or peer; callers own where values come from |
| 835 | Loop with unreachable exit | tested | loops only over fixed tables and the input string |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.
