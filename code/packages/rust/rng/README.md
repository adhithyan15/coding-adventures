# rng (Rust)

Pseudorandom number generator library implementing LCG, Xorshift64, and PCG32.
Output values are identical to the Go reference implementation for the same seed.

**Not cryptographically secure:** state is recoverable from output. Never use for
keys, tokens, nonces, IDs or anything an attacker must not predict.

## Algorithms

### LCG — Linear Congruential Generator (Knuth 1948)
`state = (state × 6364136223846793005 + 1442695040888963407) mod 2^64`
Output: upper 32 bits. Full period 2^64.

### Xorshift64 (Marsaglia 2003)
Three XOR-shifts on 64-bit state. Period 2^64−1. Seed 0 → replaced with 1.
Output: lower 32 bits.

### PCG32 (O'Neill 2014)
LCG + XSH RR permutation (XOR-Shift High / Random Rotate). Passes all known
statistical test suites (TestU01 BigCrush, PractRand).

## Usage

```rust
use rng::{Lcg, Xorshift64, Pcg32};

let mut g = Pcg32::new(42);
let v: u32  = g.next_u32();              // uint32 in [0, 2^32)
let u: u64  = g.next_u64();              // uint64 in [0, 2^64)
let f: f64  = g.next_float();            // float64 in [0.0, 1.0)
let n: i64  = g.next_int_in_range(1, 6); // die roll, inclusive
```

## Known Reference Values (seed=1)

| Call | LCG        | Xorshift64 | PCG32      |
|------|------------|------------|------------|
| 1st  | 1817669548 | 1082269761 | 1412771199 |
| 2nd  | 2187888307 | 201397313  | 1791099446 |
| 3rd  | 2784682393 | 1854285353 | 124312908  |

## Implementation Notes

Rust integers panic on overflow in debug mode. All 64-bit arithmetic uses
`wrapping_mul` / `wrapping_add` to match C-style modular semantics exactly.
The PCG32 rotate uses `u32::rotate_right` which maps to a single `ROR`
instruction on x86-64.

## Development

```bash
cargo test
# or via build-tool
bash BUILD
```

Tests: 27 unit, 2 hostile-input (`tests/hostile.rs`), 4 conformance
(`tests/conformance.rs`) and 1 documentation test. `BUILD` also runs fmt,
clippy, rustdoc with warnings denied, the tests in release mode and the
capability checks against `effect_certificate.json`. Line coverage is not
gated.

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
| 190 | Integer Overflow to Buffer Boundary | tested | all mixing is wrapping by definition; span arithmetic is exact at 2^64 (`tests/hostile.rs`, shared corpus). No proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | no output in any language is produced |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | fixed-size state, no allocation; rejection sampling accepts more than half of draws |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | constant state; expected draws per call below 2 (argument, not measured) |
| 208 | Observable Timing Discrepancy | excluded | no secrets may be given to it (row 330) |
| 330 | Use of Insufficiently Random Values | **gap** | **not cryptographic**: state is recoverable from output. Never use for keys, tokens, nonces or anything an attacker must not predict |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography is offered |
| 326 | Inadequate Encryption Strength | excluded | offers no encryption and holds no keys; its output is not secret material (row 330) |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user at a time |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | no shared external resource is checked and then used |
| 502 | Deserialization of Untrusted Data | excluded | nothing is deserialized |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | all seeds accepted; `min > max` is refused by panic |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | truncations select output bits by design; pinned by the cross-language corpus |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | excluded | no indexing |
| 248 | Uncaught exception / reachable panic (and 617) | **gap** | `next_int_in_range` panics when `min > max`; a caller passing untrusted bounds must check them first |
| 252 | Unchecked return value | excluded | nothing returns a failure |
| 345 | Insufficient verification of data authenticity (storage, peer) | excluded | reads no storage and no peer |
| 835 | Loop with unreachable exit | tested | rejection loops terminate for these generators, whose output is not stuck (statistical, not proved) |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.
