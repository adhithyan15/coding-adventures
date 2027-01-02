# DIO01 — `mono-clock`: monotonic ticks, deadlines and a simulated clock

Parent: [PRN00](PRN00-composable-print-stack.md). Used by DIO00, DQ02 and every
layer with a deadline. Status: **build**, milestone 1.

## Purpose and layer

A shared primitive below the link layer. `wall_clock::Instant` is `f64` seconds
since the Unix epoch: it can jump when the host clock is corrected, and soft
floating point is costly on small boards. Deadlines, leases and retry pacing
need a monotonic integer. `wall-clock` is unchanged and stays in use for human
timestamps, retention ages and calendar deadlines, injected separately.

| Question | Clock |
|---|---|
| "has this I/O taken too long", "is this worker stuck" | `mono-clock` |
| "is this item's due date near", "how old is this record" (must survive restarts) | a wall source, never this crate |

`Ticks` from different runs, or different clocks, are not comparable and must
never be persisted.

## API

```rust
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Ticks(pub u64);                        // microseconds since an arbitrary start
impl Ticks {
    pub fn saturating_add(self, d: core::time::Duration) -> Ticks;
    pub fn saturating_since(self, earlier: Ticks) -> core::time::Duration;
}
pub trait MonoClock { fn now(&self) -> Ticks; }   // never decreases
pub trait Pacer { fn pause(&mut self, d: core::time::Duration); }

pub enum Wait { NoWait, Until(Ticks) }            // every blocking call takes one
impl Wait {
    pub fn after(clock: &dyn MonoClock, d: core::time::Duration) -> Wait;
    pub fn after_capped(clock: &dyn MonoClock, d: Duration, max: Duration) -> Wait;
    pub fn is_expired(&self, now: Ticks) -> bool; // NoWait is never "expired": one attempt
    pub fn may_retry(&self, now: Ticks) -> bool;  // false for NoWait and once expired
}

#[cfg(feature = "sim")]
#[derive(Clone)]
pub struct SimClock { /* Rc<Cell<u64>> */ }
impl SimClock {
    pub fn new() -> Self;
    pub fn advance(&self, by: core::time::Duration);
}
impl MonoClock for SimClock { .. }
impl Pacer for SimClock { .. }                    // pause = advance

#[cfg(feature = "std")]
pub struct StdClock { /* std::time::Instant origin */ }   // MonoClock + Pacer (thread::sleep)
```

`StdClock` exists only with feature `std`, is constructed only by a program's
`main`, and is never a default. No reusable crate may construct one.

`saturating_add` rounds a duration **up** to a whole microsecond, and so does
everything built on it (`Wait::after`, `SimClock::advance` and `pause`), so a
sub-microsecond pause still moves a `SimClock`. Truncating instead would make
`Wait::after(c, 1ns)` expired before any time had passed, and would let a loop
that pauses for less than a microsecond never advance a `SimClock`.

A reading is the true time rounded **down**. `Wait::after` therefore adds one
extra tick for a nonzero `d`: a deadline is never early (it may be up to one
tick late), and a zero `d` is expired at once. `saturating_add` alone is tick
arithmetic, not a deadline.

## Using deadlines

* A retry loop tests `may_retry`, not `is_expired`: `NoWait` never expires, so
  it would be retried for ever. A clock may stop, so also bound the attempts.
* A timeout from an untrusted source must be clamped by the caller, with
  `after_capped` and a maximum that suits the operation.
* `StdClock` uses `std::time::Instant`, which does not count suspended time on
  Linux or macOS. A lease or deadline held across sleep looks valid on resume.
  Leases shared between hosts need a suspend-aware clock adapter or fencing
  tokens that the resource checks ([DQ02](DQ02-durable-queue.md), "Fencing").

## Errors

None. All arithmetic saturates.

## Build facts

- `no_std` (`alloc` only with feature `sim`, for the `Rc`).
  `#![forbid(unsafe_code)]`.
- Dependencies: none.
- `required_capabilities.json`: the library core declares `[]`. The `std`
  feature reads a monotonic clock and sleeps; it declares that in the manifest
  with the justification "explicit opt-in adapter".

## Fake

`SimClock` is the fake. It moves only when told to, so a test that hangs on a
deadline fails deterministically instead of sleeping.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| MC-P1 | `now` never decreases over any sequence of advances | wrapping add |
| MC-P2 | `saturating_since` of a later `earlier` is zero | wrapping subtraction |
| MC-P3 | `Wait::after(c, d)` is expired exactly when `c` has advanced by `d` (rounded up to whole microseconds) plus one tick, at once if `d` is zero (short of saturation); from any sub-tick start it is never early | uses `>` for `>=`; omits the extra tick |
| MC-P4 | clones of one `SimClock` agree | clone copies the value |

E4: byte-decoded advance/query sequences, 50,000 cases. Hostile:
`Duration::MAX`, advance at `u64::MAX`. E5: the saturating arithmetic is a
Warrant candidate. Coverage 95% (the `std` adapter has a smoke test that
asserts only monotonicity, never elapsed wall time).
