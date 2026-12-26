# DQ03 — `schedule-policy`: which item next

Parent: [PRN00](PRN00-composable-print-stack.md). Consulted by
[DQ02](DQ02-durable-queue.md). Status: **build**; the index, FIFO and
priority ordering with reprioritisation are demonstrated in milestone 2;
ordering across a pool, including deadline and budget ordering, is exercised end
to end in milestone 3. Priority scheduling is a top-priority deliverable.

## Purpose and layer

A pure, deterministic ordering layer for any set of waiting work: an application
gives items a priority, an optional deadline and a cost; an injected **policy**
turns those into an order; an **index** answers "what is first now" at bounded
cost. It performs no I/O, reads no clock, and knows nothing about queues,
durability or what the items are. Consumers of a queue call "claim next" and
never learn why an item came first.

## Existing scheduling work: reuse or new

| Existing | What it is | Decision |
|---|---|---|
| `vos-sched-contract` (VOS10) | dispatch among at most `N = 8` threads; priority **is** the id and is static; `set_priority`, time and deadlines are excluded on purpose | not reusable as code. **Its shape is reused**: a safety tier (the chosen item was waiting and allowed) distinct from a policy tier (it is the first under the order), and no notion of "current" in the state |
| `vos-sched-fp-bitmap`, `-rr`, `-any` | implementations of that trait, Warrant-proved at `N = 8` | not reusable (8 static ids). Their evidence style (contract lemmas plus mutants) is the model for this crate's E5. A bitmap of priority levels only works for a static integer order, not deadline or aging orders |
| `heap` (DT04, DT04d) | binary heaps, `std`, no removal or key change | not used: reprioritise and cancel need removal by key, lazy deletion would grow without bound, and the crate is not `no_std`. `alloc`'s ordered set gives insert, remove and minimum in `O(log n)` |
| `HOS04d` virtual deadline queue | timers ordered by (deadline, id), advanced by explicit virtual time | ideas reused (explicit time, stable tie-break, wake index); it is a timer service with a JSON profile, not a ready order |
| `os-job-core` / `os-job-runtime` | triggers for operating-system schedulers | different problem |
| `task-app-scheduling-engine` | critical-path dates over a dependency graph | different problem (offline plan, not dispatch). Dependencies between items are out of scope here |
| DB14 deterministic schedules | replayable worker turns for concurrency tests | testing technique reused in DQ02 |

## Types

```rust
pub struct ItemId(pub u64);            // also the submission sequence: smaller = earlier
pub struct Priority(pub u16);          // higher = more urgent; meaning belongs to the application
pub struct WallSecs(pub u64);          // seconds, from a source that survives restarts
pub struct Cost(pub u32);              // effort in application units; 0 means negligible

pub struct ItemOrder { pub id: ItemId, pub priority: Priority,
                       pub deadline: Option<WallSecs>, pub cost: Cost }

pub struct Rank(pub i64);              // smaller goes first; ties broken by ItemId
pub struct Ranked { pub rank: Rank, pub changes_at: Option<WallSecs> }

pub trait OrderingPolicy {
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked;
}
```

Laws every policy obeys (checked by a public conformance function that any
implementor calls in its tests):

1. `rank` is a pure function of its arguments and the policy's configuration.
2. If `changes_at = Some(c)` then `c > now`, and the rank is the same for every
   time in `[now, c)`. `None` means it never changes.
3. For one item, the chain of `changes_at` instants from any time has at most
   `MAX_TRANSITIONS = 16` entries.

The conformance function is
`check_laws(policy, items, times) -> Result<(), LawViolation>`; it samples
each promised interval at its start, second instant, middle and last instant.

## Time

Two clocks, never mixed:

| Use | Clock | Why |
|---|---|---|
| deadlines, escalation | `WallSecs`, passed in as `now` | must mean the same thing after a restart |
| leases, I/O timeouts (DQ02 and below) | `mono-clock` (DIO01) | must not jump |

The index keeps a high-water mark: its effective `now` never goes backwards, so
a wall clock corrected backwards cannot lower anything already escalated within
a run. A forward jump escalates early; reopening rebuilds the index from the
current time. A host with no wall source passes `WallSecs(0)`: deadline
escalation then never fires (unless a deadline is within a stage lead of zero),
and everything else still works.

## Provided policies

| Policy | Rank | Time-varying | Starvation |
|---|---|---|---|
| `Fifo` | 0 (order is the id) | no | impossible |
| `StrictPriority` | `-priority` | no | **possible**: a steady supply of higher priority blocks lower |
| `Aging { bypass: u32 }` | `id - priority * bypass` | no | **bounded**: see below |
| `EarliestDeadline` | the deadline; no deadline gives `i64::MAX` | no | possible for items without a deadline |
| `ValueDensity { scale: u32 }` | `-(priority * scale / max(cost, 1))` | no | possible for large low-value items |
| `DueWindow { window_secs: u64 }` | urgent (`now >= deadline - window_secs`): by deadline, then priority; every urgent item before every other. Otherwise `-priority` | yes, once | possible for low priority without a deadline |
| `Escalate<P> { stages, inner: P }` | `inner` applied to the item with priority raised by the current stage's boost (saturating) | yes | as `inner` |

`EarliestDeadline` ranks a deadline as itself, saturating one below `i64::MAX`,
so an item with any deadline precedes every item without one.
`Escalate::new(stages, inner)` refuses a bad stage list with `BadConfig`.
`Escalate` stages are up to 8 pairs `(lead_secs, boost)`, leads strictly
decreasing and boosts non-decreasing. A stage applies once
`now >= deadline.saturating_sub(lead)`, so urgency only rises as a deadline
approaches; `lead = 0` means "overdue". `changes_at` is the start of the next
stage. A boost of `u16::MAX` puts the item at the top priority. Items are never
dropped for being overdue; that is the application's decision. To express
"items that expire come first", use `Escalate` over `Aging`; to express "soonest
deadline first, always", use `EarliestDeadline`.

**Due first (`DueWindow`).** An item is urgent from
`deadline.saturating_sub(window_secs)` on, which includes overdue; before that
its `changes_at` is that instant, its only transition. Its rank is
`-priority` while not urgent, and when urgent
`i64::MIN + min(deadline, 2^46) * 2^16 + (65,535 - priority)`: below every
non-urgent rank, earlier deadline first, then higher priority, then submission
order. Deadlines past `2^46` seconds are not told apart. An application with
signed priorities maps them to `priority + 32768`.

**Bounded bypass (`Aging`).** A later item `y` is ordered ahead of an earlier
item `x` only if `y.id - x.id < (y.priority - x.priority) * bypass` (effective
priorities). Since priorities are 16-bit, at most `65,535 * bypass` later
submissions can ever overtake `x`, with no clock, no rewriting of ranks and
across restarts. The bound holds under `Escalate<Aging>`. `bypass = 0` is FIFO.
Arithmetic is checked; the index refuses ids above `2^62` (`IdOutOfRange`)
under every policy. An item
excluded by a budget filter is not protected by this bound.

Applications may implement `OrderingPolicy` themselves. A custom policy that
breaks law 2 or 3 gets a wrong order, never a panic or unbounded work: after
`MAX_TRANSITIONS` re-arms for one item the index stops re-arming it.

A policy or filter that **panics** is not caught: the panic reaches the caller,
and no item is lost. A failed `insert` adds nothing and a failed `update`
leaves the item where it was. A re-ranking that panicked is tried once more by
the next call. If it panics again, the call after that does not ask the policy:
it sets the item aside, behind every other item (rank `i64::MAX` and a tie key
after every id), stops
re-arming it, and names it in `stuck()` until `update` or `remove`. So a
policy that panics every time for one item fails at most two calls for it, and
the other items are served. The count is kept in the item itself; nothing is
caught, and a build that aborts on panic is outside this.

Stacked `Escalate` wrappers add their chains: the stages of every layer and the
inner policy's changes must total at most `MAX_TRANSITIONS`. `check_laws`
reports `TooManyChanges` for a stack that does not.

## Cost and a limited budget

"Spend a limited amount of time on the most valuable work" is two things:

- **order**: `ValueDensity` (or any policy) says what is most worth doing;
- **filter**: the caller passes the remaining budget to `first`, and items
  costing more are skipped.

Calling repeatedly while subtracting each cost gives the greedy fill. **Greedy is
not an optimal packing** (one large item can beat several dense small ones);
optimal selection is out of scope, and an application that computes a better set
expresses it through priorities.

## Index

```rust
pub struct IndexConfig { pub capacity: u32,
                         pub cost_bounds: Vec<Cost>,   // 0..=16 ascending bucket limits
                         pub max_scan: u16 }
pub struct Filter<'a> { pub budget: Option<Cost>,
                        pub accept: Option<&'a dyn Fn(ItemId) -> bool> }
pub enum Pick { Item(ItemId), Empty, NoneEligible { scan_limited: bool } }

pub struct ReadyIndex { /* policy, ordered sets, wake set, per-item entry, high-water now */ }
impl ReadyIndex {
    pub fn new(policy: Box<dyn OrderingPolicy>, config: IndexConfig) -> Result<Self, IndexError>;
    pub fn insert(&mut self, item: ItemOrder, now: WallSecs) -> Result<(), IndexError>;
    pub fn update(&mut self, item: ItemOrder, now: WallSecs) -> Result<(), IndexError>;  // reprioritise
    pub fn remove(&mut self, id: ItemId) -> bool;
    pub fn first(&mut self, now: WallSecs, filter: &Filter<'_>) -> Pick;   // does not remove
    pub fn advance(&mut self, now: WallSecs, max: u32) -> bool;            // true when nothing is due
    pub fn len(&self) -> usize;
    pub fn stuck(&self) -> Option<ItemId>;  // set aside after a panicking re-ranking
}
pub enum IndexError { Full, Duplicate, Unknown, IdOutOfRange, BadConfig }
```

`first` does not remove, unlike `dispatch` in VOS10: a durable consumer records
the claim first and calls `remove` after the record is safe.

State: `entries: BTreeMap<ItemId, (ItemOrder, Rank, bucket, Option<WallSecs>, rearms)>`;
one `BTreeSet<(Rank, ItemId)>` per cost bucket (bucket `i` holds costs
`<= cost_bounds[i]` not in a lower bucket; one extra bucket for larger costs);
`wake: BTreeSet<(WallSecs, ItemId)>`.

```text
first(now, filter):
    now = max(now, high_water); high_water = now
    while wake.min.time <= now: pop it; re-rank that item; move it in its bucket; re-arm
    candidates = head, in (rank, id) order and passing `accept`, of every bucket
                 wholly within the budget (all buckets if no budget)
    plus, for the one bucket the budget cuts through, the first item that fits
    return the least candidate
```

The candidate buckets are read as one merged sequence in `(rank, id)` order, so
the first item that passes is the answer. Each item that fails `accept` counts
against `max_scan` for the whole call; reaching it while items remain returns
`NoneEligible { scan_limited: true }`, and nothing is guessed. Over-budget
items, which only the bucket the budget cuts through can hold, are counted
apart: after `max_scan` of them the rest of **that bucket** is left out of the
call, and the wholly affordable buckets are still read. So expensive items
cannot starve a wholly affordable one. An affordable item behind them in the
cut bucket is not reached: a budget equal to a bucket limit cuts no bucket. If
a call that left the bucket out finds nothing, it answers
`scan_limited: true`. With `max_scan = 0` up to one of each kind is
still examined: one over-budget item and one other (refused, or the answer).

| Operation | Cost (`n` items, `B <= 17` buckets) |
|---|---|
| `insert`, `update`, `remove` | `O(log n)` |
| due transitions | `O(log n)` each, at most 16 per item between updates, so amortised constant per item |
| `first`, no filter | `O(B log n)` |
| `first`, with filter | `O((B + max_scan) B + B log n)` |

A single call can find many items due at once (bounded by `capacity`);
`advance` lets a superloop spread that work between claims. `first` always
finishes pending transitions so the answer is exact.

## Build facts

`no_std + alloc`, `#![forbid(unsafe_code)]`, no dependencies.
`required_capabilities.json`: `[]`. No fake is needed: time and policy are
parameters. Faults to simulate are time faults: clock jumps both ways, a clock
stuck at zero, a policy that breaks its laws.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| SP-P1 (safety) | `first` returns a present item that passes the filter | returns a removed item |
| SP-P2 (policy) | unless `scan_limited`, the result has the least `(rank, id)` among eligible items, ranks computed at the effective now (checked against a full sort). Not eligible for that call: what follows the `max_scan`th over-budget item in the cut bucket | due items not re-ranked |
| SP-P3 | after `update`, the item appears exactly once, at its new place | old entry left behind |
| SP-P4 | equal rank is first come, first served | tie broken by insertion into the set |
| SP-P5 | `Aging`: overtaking never exceeds the bound, under any mix of submit, update and take | rank uses time of insert into the index |
| SP-P6 | `Escalate`: an item's effective priority never falls as `now` rises | stages compared in reverse |
| SP-P7 | a backwards clock changes nothing | high-water mark dropped |
| SP-P8 | the same operations and times give the same picks, and rebuilding the index from items alone at the same time gives the same order | rank depends on history |
| SP-P9 | work per call is bounded as stated (operation counter in test builds): a filtered `first` examines at most `2 * max(max_scan, 1)` items | linear scan |
| SP-P10 | each provided policy passes the law conformance function | `changes_at` one second late |

E4: byte-decoded operation, time and policy sequences against a naive
sort-everything model, 500,000 cases. Hostile: `deadline < lead`, `u64::MAX`
times, `u16::MAX` priority with `bypass = u32::MAX`, 0 buckets, capacity 0.
E5: the `Aging` bypass inequality and `Escalate` monotonicity are Warrant
candidates, with a DRAT-checked bounded miter as fallback (`proved-over-model`);
the index is `not-yet-provable` (model-tested). Coverage 95%.

## Build order

Types and `Fifo`; the index with the naive model test; `StrictPriority`,
`Aging`, `EarliestDeadline`; `Escalate` and the wake set; cost buckets,
`ValueDensity` and filters; conformance function and fuzzing.
