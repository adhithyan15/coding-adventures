# mono-clock

Monotonic ticks, deadlines, a simulated clock and an opt-in host clock.
Spec: [`DIO01-mono-clock.md`](../../../specs/DIO01-mono-clock.md).

## Where it sits

A shared primitive below the link layer. Anything with a deadline, a lease or
a retry pause (fault-injecting fakes, device links, durable queues) takes a
`&dyn MonoClock` from its caller. Wall-clock time (due dates, retention ages)
is a different thing and comes from `wall-clock`.

| Feature | Adds | Who turns it on |
|---|---|---|
| (none) | `Ticks`, `Wait`, `MonoClock`, `Pacer`; `no_std`, no `alloc` | libraries |
| `sim` | `SimClock`, the fake (`alloc`) | tests |
| `std` | `StdClock` (`Instant` + `thread::sleep`) | a program's `main` only |

## Usage

```rust
use core::time::Duration;
use mono_clock::{MonoClock, Pacer, SimClock, Wait};

fn poll_until_ready(
    clock: &dyn MonoClock,
    pacer: &mut dyn Pacer,
    mut ready: impl FnMut() -> bool,
) -> bool {
    let wait = Wait::after(clock, Duration::from_millis(5));
    // Bounded by time *and* by poll count.
    for _ in 0..1_000 {
        if ready() {
            return true;
        }
        // Not `is_expired`: that would retry a `NoWait` for ever.
        if !wait.may_retry(clock.now()) {
            break;
        }
        pacer.pause(Duration::from_millis(1));
    }
    false
}

let clock = SimClock::new();
let mut pacer = clock.clone();
assert!(!poll_until_ready(&clock, &mut pacer, || false));
```

## Using deadlines safely

* **Retry loops** test `wait.may_retry(now)`: false for `NoWait` (one attempt
  only) and once expired. Also bound the number of attempts.
* **Never early:** `Wait::after` adds one tick, because a reading is the time
  rounded down.
* **Untrusted timeouts** (peer, file, user input) must be clamped:
  `Wait::after_capped(clock, asked, MAX)`, with the caller's own `MAX`.
* **Suspend:** `StdClock` does not count time asleep on Linux or macOS, so a
  lease held across sleep looks valid on resume. Leases shared between hosts
  need a suspend-aware clock adapter or fencing tokens
  ([DQ02](../../../specs/DQ02-durable-queue.md), "Fencing").

## Properties

| ID | Property | Mutant it rejects | Evidence |
|---|---|---|---|
| MC-P1 | `now` never decreases over any sequence of advances | wrapping add | tested (E3, fuzzed E4) |
| MC-P2 | `saturating_since` of a later instant is zero | wrapping subtraction | tested (E3) |
| MC-P3 | `Wait::after(c, d)` is expired exactly when `c` has advanced by `d` (rounded up to whole microseconds) plus one tick, at once if `d` is zero (short of saturation); from any sub-tick start it is never early | `>` for `>=`; no extra tick | tested (E3, fuzzed E4) |
| MC-P4 | clones of one `SimClock` agree | clone copies the value | tested (E3) |

Nothing here is proved yet. The saturating arithmetic is a Warrant candidate.

## Fault matrix

`SimClock` returns no errors. What a test can inject with it:

| Fault | Handling | Recovery | Test (`tests/fault_matrix.rs`) |
|---|---|---|---|
| time stands still | callers bound loops by poll count as well as deadline | deadlines work once time moves | `time_stands_still` |
| time leaps forward | pending deadlines are expired | later deadlines are unaffected | `time_leaps_forward` |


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
| 190 | Integer Overflow to Buffer Boundary | tested | time arithmetic saturates; checked against a `u128` model by fuzzing. No proof |
| 78 | OS Command Injection | excluded | the manifest and effect certificate declare only `time:read` and `time:sleep` (the `std` adapter) |
| 89 | SQL Injection | excluded | the manifest and effect certificate declare only `time:read` and `time:sleep` (the `std` adapter) |
| 22 | Path Traversal | excluded | no paths; the only host effects are the monotonic clock and sleep, behind the `std` feature |
| 79 | Cross-Site Scripting (XSS) | excluded | the manifest and effect certificate declare only `time:read` and `time:sleep` (the `std` adapter) |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | no output in any language is produced |
| 117 | Log Injection | excluded | the manifest and effect certificate declare only `time:read` and `time:sleep` (the `std` adapter) |
| 400 | Uncontrolled Resource Consumption | tested | no allocation in the core; `SimClock` holds one shared counter |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | constant time per operation |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | `SimClock` is `Rc`, so not `Send`; `StdClock` only reads the OS clock and sleeps |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | no shared external resource is checked and then used |
| 502 | Deserialization of Untrusted Data | excluded | nothing is deserialized |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | every `Duration` and tick value is accepted and saturated (`duration_max_saturates`, `saturating_since_covers_the_whole_range`) |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | `u64::try_from` with saturation |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | excluded | no indexing |
| 248 | Uncaught exception / reachable panic (and 617) | tested | fuzz and hostile tests; no proof |
| 252 | Unchecked return value | excluded | nothing returns a failure |
| 345 | Insufficient verification of data authenticity (storage, peer) | excluded | reads no storage and no peer; the host monotonic clock is trusted |
| 835 | Loop with unreachable exit | excluded | the crate has no loop that waits; callers must also bound polls, since a clock may stop |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

## Tests

`tests/properties.rs` (E3, fixed seed), `tests/fuzz_targets.rs` (50,000
byte-decoded sequences against a `u128` model, at most 256 steps and 4 KiB of
heap per case) and `tests/hostile.rs` (`Duration::MAX`, the end of time).

Coverage of `src/` (`cargo llvm-cov -p mono-clock --summary-only`, Rust 1.100.0;
not gated in `BUILD`): 100% of lines (53/53). Branch coverage was not measured.
