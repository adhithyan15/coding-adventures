# EVT00 — `event-hub`: bounded publish/subscribe with replayed state

Parent: [PRN00](PRN00-composable-print-stack.md). Status: **build**,
milestone 1.

## Purpose and layer

A generic observer primitive: typed events go from one publisher to a bounded
number of subscribers, and a late subscriber can learn the latest state. It
knows nothing about devices or printing; those event types belong to the crates
that publish them (for example DQ04).

`actor` is an in-process mailbox and `event-loop::EventSource` is `std` and
returns an unbounded `Vec`. Neither bounds memory or replays state, so neither
is reused; the `std` wrapper described below adapts to `EventSource`.

## API

```rust
pub struct HubLimits { pub max_subscribers: u16, pub max_capacity: u16 }
pub struct Hub<E: Clone> { .. }
pub const MAX_SEQ_PROPOSAL: u64 = 1 << 63;
pub struct SubscriptionOptions { pub capacity: u16, pub overflow: Overflow }
pub enum Overflow { DropOldest, DropNewest }
pub struct HubTag(pub u64);                    // caller's name for a hub
pub struct SubId(..);                          // tag, index, generation
pub struct ForeignId;                          // another hub's id
pub enum Delivery<E> { Event { seq: u64, event: E }, Lagged { missed: u64 } }
pub enum HubError { TooManySubscribers, InvalidCapacity, Allocation }

impl<E: Clone> Hub<E> {
    pub fn new(tag: HubTag, limits: HubLimits) -> Self;
    pub fn subscribe(&mut self, o: SubscriptionOptions) -> Result<SubId, HubError>;
    pub fn unsubscribe(&mut self, id: SubId) -> Result<(), ForeignId>; // stale: no effect
    pub fn publish(&mut self, event: E) -> u64;            // returns seq, starting at 1
    pub fn poll(&mut self, id: SubId) -> Result<Option<Delivery<E>>, ForeignId>;
    pub fn last_seq(&self) -> u64;
    pub fn source_faults(&self) -> u64;                    // answers refused
    pub fn with_source(tag: HubTag, limits: HubLimits, source: Q) -> Hub<E, Q>;
}
pub trait SeqSource { fn next_seq(&mut self, last: u64) -> u64; }  // Hub<E, Q = Counter>

pub struct Retained<S: Clone> { .. }           // latest state and the seq it reflects
impl<S: Clone> Retained<S> {
    pub fn set(&mut self, seq: u64, state: S);             // older seq is ignored
    pub fn get(&self) -> Option<(u64, &S)>;
    pub fn covers(&self, seq: u64) -> bool;    // is this event already in the state?
}
```

## Semantics

- **Pull, not callbacks.** `publish` only appends to per-subscriber rings. It
  never calls subscriber code, never blocks and never fails, so there is no
  re-entrancy and no slow-subscriber stall, and it works in a bare-metal
  superloop.
- **Loss with notice.** A full ring under `DropOldest` discards the oldest
  event; the next `poll` yields `Lagged { missed }` before the surviving events.
  Under `DropNewest`, once the ring is full every further event is counted and
  discarded until the subscriber has drained the ring and read one
  `Lagged { missed }`; delivery then resumes. In both cases no event appears
  after one with a higher `seq`, and each gap is announced where it is.
- **Replay.** Events are changes; state is recoverable. A new (or lagged)
  subscriber subscribes first, then reads `Retained`, then ignores events whose
  `seq` is not greater than the snapshot's. The publisher publishes and then
  sets the retained state with that `seq`.
- **Ids and numbers.** An id carries the `HubTag` the caller gave its hub; any
  other tag gets `ForeignId` and nothing changes. The hub draws no randomness,
  so hubs whose ids could meet must be given different tags. `seq` is a `u64`
  and is not expected to wrap (it saturates).
- **Abandoned subscriptions.** Each must be unsubscribed; until then it holds
  its place and ring (bounded by `HubLimits`).
- **Panics.** `E::clone` and `E`'s destructor should not panic. If one does,
  the panic reaches the publisher, and every subscriber not yet served is told
  it missed the event: nothing is lost silently. `DropNewest` counts it behind
  the waiting events; `DropOldest` can only note a gap in front, so its waiting
  events are given up and counted too. A panicking `SeqSource` publishes
  nothing. A publisher that catches the panic and finds `last_seq()` moved
  must `set` the retained state (event included) at `last_seq()` before anyone
  polls or publishes again, or a lagged subscriber silently diverges.
- **Injected numbering.** The hub uses `source.next_seq(last)` only if it is at
  least `last + 1` and at most `MAX_SEQ_PROPOSAL` (`2^63`). Otherwise it uses
  `last + 1` and adds one to `source_faults()`. So a source that repeats or goes
  backwards cannot reorder, and one absurd answer cannot use up the numbers. A
  source that jumps (within the ceiling) leaves a hole that is not a loss: loss
  is only ever `Lagged`. The fake
  `FaultySeqSource` (feature `fake`) injects repeat, backwards, zero, jump and
  `u64::MAX`.
- **Not durable.** Events are lost on restart. Anything that must survive is
  queried from its durable owner.
- **Memory.** At most `max_subscribers * max_capacity` events plus the retained
  values. Rings are allocated at subscribe time; `publish` itself allocates
  nothing, but `E::clone` may, and event size is the caller's to bound (`Rc` or
  `Arc` for large ones).
- **Threads.** The core is single-owner (`&mut self`). A `std` wrapper
  (`Mutex` + `Condvar`, plus an `event_loop::EventSource` adapter that drains at
  most `capacity` items) lives in the consuming program, or later in an
  `event-hub-sync` crate.

## Build facts

`no_std + alloc`, `#![forbid(unsafe_code)]`, no dependencies.
`required_capabilities.json`: `[]`. The only dependency is `SeqSource`. Other
faults it must tolerate are subscriber behaviours: never polling, unsubscribing
mid-stream, subscribing late.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| EH-P1 | a subscriber that keeps up receives every event, once, in order | skips one |
| EH-P2 | delivered plus `missed` equals the number published since subscribe, after draining | miscounts a drop |
| EH-P3 | delivered `seq` values strictly increase | DropOldest reorders |
| EH-P4 | `Lagged` appears exactly at the gap | marker queued at the wrong end |
| EH-P5 | retained state plus later events equals state folded from all events | state stamped one event early, so a covered event is applied again |
| EH-P6 | a stale `SubId` never reads another subscriber's ring | generation not checked |
| EH-P7 | memory is bounded regardless of publish count | ring grows |
| EH-P8 | whatever the source proposes (`u64::MAX` included), `seq` strictly increases, for fewer than `2^63` publications | trusts the source; accepts any forward answer |

Fault matrix: each `FaultySeqSource` fault, and the subscriber behaviours never
polling, a partial drain after a burst, unsubscribing mid-stream, subscribing
late, one subscriber too many, a ring that cannot be allocated, and a panic in
the event's `clone`, its destructor or the source. Each is
followed by a check that the same hub works.

Mutants live in the tests only (a wrapper around the public API per bug). A
test allows only listed `cfg` lines in the sources and only the features
`default` and `fake`, so no build option brings a bug back. It cannot detect a
flag tested by an ordinary `if`.

E4: byte-decoded operation sequences against a `Vec` model, 200,000 cases.
Hostile: capacity 0 (`InvalidCapacity`), maximum subscribers, `missed` near
`u64::MAX` (saturates). E5: ring index and `missed` accounting are a Warrant
candidate over small capacities; otherwise `not-yet-provable`. Coverage 95%.
