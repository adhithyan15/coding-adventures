# DQ04 — `durable-lifecycle`: durable, idempotent stage tracking

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on
[DQ00](DQ00-record-log.md), [IDM00](IDM00-idempotency-store.md),
[EVT00](EVT00-event-hub.md). Complements [DQ02](DQ02-durable-queue.md). Status:
**build**, after DQ02.

## Purpose and layer

A queue answers "was the work done". Many items then move through further
stages, each confirmed by something outside the program: a device report, a
person, a scan. This crate records, durably and exactly once, which stage each
item is in and how it got there, validates moves against a stage graph **the
application supplies**, and finds items that have stopped moving. It knows
nothing about what items or stages mean. An example graph, generically:
`produced -> confirmed -> verified -> closed`, with a side branch to
`rejected`.

## Stage graph

```rust
pub struct StageId(pub u16);
pub struct GraphId(pub u16);
pub struct Stage { pub id: StageId, pub terminal: bool, pub max_dwell_secs: Option<u64> }
pub struct StageGraph { /* up to 64 stages, up to 256 edges, one initial stage */ }
impl StageGraph {
    pub fn new(stages: &[Stage], edges: &[(StageId, StageId)], initial: StageId)
        -> Result<Self, GraphError>;
    pub fn allows(&self, from: StageId, to: StageId) -> bool;
}
pub enum GraphError { TooLarge, DuplicateStage, UnknownStage, DuplicateEdge,
                      EdgeFromTerminal, Unreachable, NoWayToTerminal }
pub trait Graphs { fn graph(&self, id: GraphId) -> Option<&StageGraph>; }   // injected
```

`new` rejects stages unreachable from the initial one and non-terminal stages
from which no terminal stage is reachable. Cycles are allowed (rework). Graphs
are configuration, not stored. Replay applies recorded moves without
revalidating, so changing a graph never breaks history; an item left in a stage
the current graph lacks is queryable and refuses moves (`UnknownStage`) until
the application supplies it again.

## API

```rust
pub struct ItemKey(/* 1..=64 bytes, chosen by the application */);
pub struct Event { pub key: Key, pub fingerprint: Fingerprint,   // IDM00
    pub to: StageId, pub expect_from: Option<StageId>,
    pub source: u16,              // application's code: who or what confirmed
    pub data: Vec<u8> }           // 0..=64 bytes, e.g. a reading or reference
pub struct Entry { pub from: Option<StageId>, pub to: StageId, pub at: Option<u64>,
    pub source: u16, pub data: Vec<u8>, pub event: Key, pub seq: u64 }
pub struct ItemState { pub graph: GraphId, pub stage: StageId, pub entered_at: Option<u64>,
    pub deadline: Option<u64>, pub moves: u32, pub dropped_history: u32 }

pub enum Applied { New { seq: u64 }, Duplicate { seq: u64 }, Conflict }
pub enum LifecycleError<E> { Log(LogError<E>), UnknownItem, ItemExists, UnknownGraph,
    UnknownStage, NotAllowed { from: StageId, to: StageId }, Terminal, WrongStage { actual: StageId },
    Full, KeyTableFull, TooLarge, BadRecord }

impl<M: LogMedium> Tracker<M> {
    pub fn open(medium: M, log: LogLimits, config: TrackerConfig, graphs: Box<dyn Graphs>)
        -> Result<Self, LifecycleError<M::Error>>;
    pub fn start(&mut self, key: &Key, fp: &Fingerprint, item: &ItemKey, graph: GraphId,
                 deadline: Option<u64>, now: Option<u64>) -> Result<Applied, ..>;
    pub fn advance(&mut self, item: &ItemKey, e: &Event, now: Option<u64>) -> Result<Applied, ..>;
    pub fn set_deadline(&mut self, item: &ItemKey, deadline: Option<u64>) -> Result<(), ..>;
    pub fn state(&self, item: &ItemKey) -> Option<ItemState>;
    pub fn history(&self, item: &ItemKey) -> &[Entry];
    pub fn in_stage(&self, stage: StageId) -> impl Iterator<Item = &ItemKey> + '_;
    pub fn stuck(&self, now: u64, limit: usize) -> Vec<Stuck>;   // oldest overdue first
    pub fn expire(&mut self, now: Option<u64>) -> Result<u32, ..>;
    pub fn events(&mut self) -> &mut Hub<LifecycleEvent>;        // EVT00
}
pub struct Stuck { pub item: ItemKey, pub stage: StageId, pub overdue_since: u64, pub why: Why }
pub enum Why { Dwell, Deadline }
pub struct LifecycleEvent { pub item: ItemKey, pub from: Option<StageId>, pub to: StageId,
    pub source: u16, pub seq: u64 }
pub struct TrackerConfig { pub max_items: u32, pub max_history: u16, pub max_closed: u32,
    pub retention: Retention, pub hub: HubLimits }
```

`now` and `deadline` are seconds from a source that survives restarts, supplied
by the caller (injected clock); the crate reads none. Times are optional for
hosts without a wall clock; dwell detection then ignores such entries.

## Semantics

- **One record per move**, carrying the move and the event key's idempotency
  `Complete`. There is no window where one exists without the other.
- **Idempotent events.** The key is checked first: a repeat with the same
  fingerprint returns `Duplicate` with the original `seq`, whatever stage the
  item is in now; a different fingerprint is `Conflict`. So a double scan
  applies once, even around a cycle.
- **Rejected events are not recorded.** An event that arrives before its
  predecessor fails with `NotAllowed` or `WrongStage`; the sender retries it
  later with the same key. The crate holds no pending events.
- `expect_from` is an optional compare-and-set.
- `start` with an existing item key under a new event key is `ItemExists`.
- An item in a terminal stage accepts no move. The newest `max_closed` terminal
  items are kept; older ones are dropped. Keys follow `Retention` (IDM00); an
  event resent after its key expires is judged by the graph again, so
  retention must exceed the longest resend window.
- History keeps the newest `max_history` entries in memory and in snapshots;
  `dropped_history` counts the rest.
- **Stuck** = non-terminal and either `now - entered_at > max_dwell_secs` for its
  stage, or `now > deadline`. Kept in an ordered index of due times, so a query
  costs `O(log n + limit)`. `stuck` changes nothing; acting on it is the
  application's job. A clock behind `entered_at` reports nothing for that item.
- **Events** are published only after the record is durable. They are not
  durable themselves: after a restart or `Lagged`, a consumer reads `state` and
  `history`, which are the truth.

## Composing with a queue

Two logs cannot be updated atomically, so order the calls for safe retry: start
tracking (idempotent `start`, key derived from the job) **before** resolving the
queue item with its confirmation. A crash between them leaves the queue item
awaiting confirmation; repeating the confirmation is harmless to both.

## Records

`version u8 | type u8 | body`, strict as in DQ02: `Start`, `Advance`,
`SetDeadline`, `ExpireKey`, and snapshot-only `Item`, `Key`, `Meta`
(next `seq`). Live state is kept below half the medium (`Full`), as in DQ02.

## Build facts

`no_std + alloc`, `#![forbid(unsafe_code)]`. Dependencies: `record-log`,
`idempotency-store`, `event-hub`. `required_capabilities.json`: `[]`.

## Fake

`record-log`'s `FaultyMedium`; a script of senders that duplicate, reorder,
delay and drop events; a clock that jumps or is absent.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| LC-Q1 | every recorded move is an edge of the graph in force when it was made | checks only the target exists |
| LC-Q2 | one event key changes state at most once | key in a second record |
| LC-Q3 | after a crash at any medium call, state equals the model before or after the call; acknowledged moves are present | publishes or acknowledges before sync |
| LC-Q4 | history is the sequence of applied moves (newest `max_history`), `seq` strictly increasing | history not rebuilt from snapshot |
| LC-Q5 | terminal items never move | terminal flag ignored on replay |
| LC-Q6 | `stuck` equals a full scan of the model | index not updated on move |
| LC-Q7 | every published event corresponds to a durable move | event before append |

LC-Q2 and Q3 are exhaustive over crash points. E4: operation scripts with
faults (200,000), record decoder and `open` on arbitrary bytes (500,000),
`StageGraph::new` on arbitrary input (200,000). Hostile: self-loop edges, 64
stages fully connected, `max_dwell_secs = u64::MAX`, items at capacity. E5:
`StageGraph` validation (reachability over at most 64 stages) is a Warrant or
DRAT-miter candidate (`proved-over-model`); the tracker is `not-yet-provable`.
Coverage 95%.
