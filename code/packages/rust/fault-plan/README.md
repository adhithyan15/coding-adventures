# fault-plan

Deterministic fault scripts: say which call fails, how and when, so a test can
reproduce a failure. Spec:
[`DIO00-fault-plan-and-device-link.md`](../../../specs/DIO00-fault-plan-and-device-link.md), part A.

## Where it sits

Test support, under every fake at every layer (log media, device links, USB).
`no_std + alloc`. Depends only on `rng`. The fake owns a `FaultPlan<Op,
Effect>`, asks it before each operation and interprets the effect itself.

## Usage

```rust
use fault_plan::FaultPlan;

#[derive(Clone, Copy, PartialEq)]
enum Op { Append, Sync }
#[derive(Clone)]
enum Effect { Fail }

// Scripted: the second sync fails.
let mut plan: FaultPlan<Op, Effect> = FaultPlan::new();
plan.queue_after(Op::Sync, 1, Effect::Fail);
assert!(plan.next(Op::Sync).is_none());
assert!(plan.next(Op::Sync).is_some());

// Random but reproducible: seed 7, 5% of appends, at most 3 faults.
let _soak = FaultPlan::random(7, 50, vec![(Op::Append, Effect::Fail)], 3);
```

Rules: queued faults for one operation fire in queue order, each counting its
skips only once the earlier ones have fired; random faults apply when no queued
fault fires; the trace keeps the first 4096 calls.

## Properties

| ID | Property | Mutant it rejects | Evidence |
|---|---|---|---|
| FP-P1 | queued faults for one op fire once, in order | LIFO | tested (E3, E4) |
| FP-P2 | a fault for op A never fires for op B | ignores `op` | tested (E3, E4) |
| FP-P3 | same seed and calls give the same faults | random source not reseeded | tested (E3) |
| FP-P4 | at most `max_faults` random faults | off by one | tested (E3, E4) |
| FP-P5 | `queue_after(k)` fires exactly on matching call k+1 | counts non-matching calls | tested (E3, E4) |

Nothing here is proved; the `per_mille` threshold is a Warrant candidate and
the rest is `not-yet-provable` (stateful container).

## Fault matrix

The effects are the caller's, so the matrix is over the ways the plan can fire,
each tried with "the operation did not happen" and "it happened and the answer
was lost" against a fake store (`tests/fault_matrix.rs`).

| Fault | Handling | Recovery | Test |
|---|---|---|---|
| queued (`queue`) | the fake returns its typed error | retry; every item stored once | `queued_fault` |
| after a skip (`queue_after`, every position) | the same | the same | `skipped_fault` |
| random, certain, capped at `max_faults` | the same, exactly `max_faults` times | retries terminate | `random_faults_stop_at_the_limit` |


## Weakness matrix

The effect certificate covers this crate's own code only, not `rng` or the
callers' `Op` and `Effect` trait implementations.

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
| 190 | Integer Overflow to Buffer Boundary | tested | skip counts and limits never underflow (`a_huge_skip_never_fires_and_never_underflows`); call counter fuzzed. No proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | no output in any language is produced |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | trace capped at 4096; the queue holds only what the test queued; fuzz heap budget |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | a call scans the queue and the table: linear in what the test scripted |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | randomness is a seeded generator for reproducible tests, never a secret |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography or keys; the seeded generator is not used for secrets |
| 326 | Inadequate Encryption Strength | excluded | no cryptography or keys; the seeded generator is not used for secrets |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user at a time |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | no shared external resource is checked and then used |
| 502 | Deserialization of Untrusted Data | excluded | nothing is deserialized |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | `per_mille` above 1000 and empty tables are defined (hostile tests) |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | table length to `i64`, lossless for any allocatable table |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | indices come from searches of the same vector; fuzz |
| 248 | Uncaught exception / reachable panic (and 617) | tested | 100,000 fuzzed sequences; no proof |
| 252 | Unchecked return value | excluded | nothing returns a failure; an ignored fault is a test bug |
| 345 | Insufficient verification of data authenticity (storage, peer) | excluded | reads no storage and no peer |
| 835 | Loop with unreachable exit | tested | loops run over finite vectors; the random source is `rng` |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

## Tests

`tests/properties.rs` (E3, fixed seed), `tests/fuzz_targets.rs` (100,000
byte-decoded sequences against a model, at most 512 steps and 256 KiB of heap
per case) and `tests/hostile.rs`.

Coverage of `src/` (rustc LLVM instrumentation, the method in
`hnl-builder/README.md`): 100% of lines (76/76) and branches (10/10).
