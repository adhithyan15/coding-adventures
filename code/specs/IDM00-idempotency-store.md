# IDM00 — `idempotency-store`: make a retried request happen once

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on
[DQ00](DQ00-record-log.md); embedded by [DQ02](DQ02-durable-queue.md) and
[DQ04](DQ04-durable-lifecycle.md). Status: **build**, milestone 2.

## Purpose and layer

A generic primitive for any request handler: a caller names a request with a
key; a repeat of the same request is recognised and answered from what happened
the first time; a different request under the same key is refused.

The closest pattern in the repo is `put_idempotent` in
`chief-of-staff-channel-store` (create-if-absent, then compare). It is tied to
`storage-core` and cannot join another state change atomically.

## Meaning is separate from durability

`Table` is a pure, deterministic state machine over `Op`s. `Store` is a `Table`
with its own `record-log`. A composite user that must "register the key **and**
change my own state" atomically embeds `Table` and writes the encoded `Op`
inside its own single log record. Two separate logs would leave a crash window
where the key is recorded and the change is not.

## API

```rust
pub struct Key(/* 1..=64 bytes */);
pub struct Fingerprint(pub [u8; 32]);       // caller's digest of the request; the crate never hashes
pub struct Note(/* 0..=64 bytes */);        // caller's handle to the work, e.g. an item id
pub struct Outcome(/* 0..=256 bytes */);
pub enum Begin { Fresh, InProgress(Note), Replay(Outcome), Conflict, Held }
pub struct Retention { pub max_entries: u32, pub max_completed: u32, pub max_age: Option<u64>,
                       pub min_age: Option<u64> }
pub enum HoldCause { Torn, Salvaged }

pub enum Op {
    Begin    { key: Key, fp: Fingerprint, note: Note },
    Complete { key: Key, fp: Fingerprint, outcome: Outcome, at: Option<u64> },
    Abandon  { key: Key },                  // in progress only: forget it
    Expire   { key: Key },                  // completed only
    Commit   { key: Key },                  // Store only: follows Begin or a first Complete
    Hold     { cause: HoldCause, set: bool }, // lost records, below
}

impl Table {
    pub fn new(retention: Retention) -> Self;
    pub fn decide(&self, key: &Key, fp: &Fingerprint) -> Begin;           // read-only
    pub fn check(&self, op: &Op) -> Result<(), IdemError>;                // would apply succeed
    pub fn apply(&mut self, op: &Op) -> Result<(), IdemError>;            // deterministic
    pub fn replay(&mut self, op: &Op) -> Result<(), IdemError>;           // apply, ignoring max_entries
    pub fn expire_ops(&self, now: Option<u64>, limit: usize) -> Vec<Op>;  // what retention removes
    pub fn snapshot_ops(&self) -> impl Iterator<Item = Op> + '_;          // completion order kept
}
pub fn encode_op(op: &Op, out: &mut Vec<u8>);
pub fn decode_op(bytes: &[u8]) -> Result<Op, OpError>;

pub struct Store<S: RecordStore> { .. }                 // the log is a DQ00 seam
impl<M: LogMedium> Store<Log<M>> {
    pub fn open(medium: M, limits: LogLimits, retention: Retention) -> Result<Self, StoreError<M::Error>>;
}
impl<S: RecordStore> Store<S> {
    // Every store error, refused or with its reply lost, is returned and
    // poisons the table (one `Full` from an append is absorbed by compacting);
    // a reopen on a clean log holds all that was acknowledged.
    pub fn open_on<R: RecordSource<Store = S, Error = S::Error>>(source: R, retention: Retention)
        -> Result<Self, StoreError<S::Error>>;
    pub fn begin(&mut self, key: &Key, fp: &Fingerprint, note: Note) -> Result<Begin, StoreError<M::Error>>;
    pub fn complete(&mut self, key: &Key, fp: &Fingerprint, outcome: Outcome, at: Option<u64>) -> Result<(), StoreError<M::Error>>;
    pub fn abandon(&mut self, key: &Key) -> Result<(), StoreError<M::Error>>;
    pub fn expire(&mut self, now: Option<u64>) -> Result<u32, StoreError<M::Error>>;
    pub fn table(&self) -> Result<&Table, StoreError<M::Error>>;   // Poisoned: no table
    pub fn held(&self) -> Option<HoldCause>;                       // also Table::held
    pub fn clear_torn_hold(&mut self) -> Result<(), StoreError<M::Error>>;
    pub fn clear_salvage_hold(&mut self) -> Result<(), StoreError<M::Error>>;
}
pub enum IdemError { Full, Exists, Unknown, AlreadyCompleted, NotCompleted, FingerprintMismatch, Held }
pub enum OpError { Truncated, TrailingBytes, UnknownTag, UnknownVersion, BadLength }
pub enum StoreError<E> { Log(LogError<E>), Idem(IdemError), BadRecord(OpError), BadConfig }
```

## Encoding

`version u8 = 1 | tag u8 (1 Begin, 2 Complete, 3 Abandon, 4 Expire, 5 Commit, 6 Hold) |
key_len u8 | key |` (tag 5 Commit has nothing more; tag 6 Hold has `key_len` 0,
`cause u8` (1 torn, 2 salvaged) and `set u8`) then by tag: Begin `fp[32] | note_len u8 | note`; Complete
`fp[32] | has_at u8 | at u64 (if has_at) | outcome_len u16 | outcome`.
Little-endian. Decoding is strict: no trailing bytes, no unknown tag or version,
`has_at` is 0 or 1, lengths within bounds.

## Semantics

| Current entry | `decide`, same fingerprint | different fingerprint |
|---|---|---|
| none | `Fresh` (`Held` while held) | the same |
| in progress | `InProgress(note)` | `Conflict` |
| completed | `Replay(outcome)` | `Conflict` |

- `Store::begin` returning `Fresh` means the `Begin` op is already durable. It
  writes nothing for the other results.
- `InProgress` after a crash is real information: the first attempt may have had
  its effect. The crate never decides; the caller resolves it (`complete` or
  `abandon`).
- `Complete` of an absent key inserts a completed entry (one-record "did it").
  `Complete` of a completed key with identical fingerprint and outcome is a
  no-op; with another outcome it is `AlreadyCompleted`. `Complete` with a
  fingerprint other than the entry's is `FingerprintMismatch`.
- A `Begin` op for a key that has an entry is `Exists` (a caller that asks
  `decide` first never sees it). `Abandon` of a completed key is
  `AlreadyCompleted`; `Expire` of an entry in progress is `NotCompleted`; either
  on an absent key is `Unknown`.
- Recovery uses `replay`, which does not enforce `max_entries`: a limit lowered
  between runs must not make an acknowledged entry unreadable.

## Torn and salvaged logs

**A key whose `Begin` may have been the discarded record is in doubt; it is
never silently `Fresh` again.** `Store` keeps this rule as follows.

* A new entry is two appends: `Begin` (or the first `Complete` of an absent
  key), then `Commit`, each synced. `Fresh` or `Ok` is returned only after both.
  With DQ00's assumption that at most the last record is lost, an acknowledged
  entry therefore survives a torn open. A surviving `Begin` without `Commit` is
  `InProgress`, which is already the in-doubt answer. Losing a later `Complete`
  leaves `InProgress`, never `Fresh`. A later caller can be answered from an
  uncommitted entry (`InProgress`, or `Ok` to a repeated `complete`), so
  `open` appends the missing `Commit` when the last record is an entry without
  one.
* After a **salvage** (`Recovery::salvaged`) any entry may be gone, and after a
  **torn tail** (`Tail::Torn`) one may be. In both cases the store's first
  append is `Hold { cause, set: true }`; `decide` and `begin` answer `Held`,
  not `Fresh`, for every absent key while any cause is held. The append ends
  `record-log`'s own warning, so the cause is recorded in it: `Salvaged` if the
  log is salvaged (whatever its tail), else `Torn`. The two causes are separate
  flags, released by separate calls (`clear_torn_hold`, `clear_salvage_hold`),
  so a later tear never downgrades a salvage hold and releasing one never
  releases the other. `held()` reports the worst. Holds survive reopen and
  compaction. A hold is set in memory before it is appended, so if the append
  answers `Full` the compaction's snapshot carries it. If it cannot be written
  the store does not open. The byte count `record-log` discarded is not kept:
  it is usually 0 after a salvage, when the loss is greatest.
* While held, existing entries answer as usual, `complete` of an absent key is
  still recorded (it states a fact, it permits nothing), and `Table::check` of
  a `Begin` of an absent key is `IdemError::Held`, so an embedding user cannot
  skip `decide`.

The torn hold is deliberately stricter than the commit records need: under
DQ00's one-lost-record assumption they already keep every acknowledged entry.
It covers an entry that an answer came from but that rot later reaches, at the
price of a person's decision after any interrupted write.

A composite user that writes `Table` ops inside its own record inherits its own
log's rules instead ([DQ02](DQ02-durable-queue.md)), and must not use a lost
entry to permit an effect.

## Retention

- Entries **in progress never expire**, by count or age.
- Completed entries expire oldest-first beyond `max_completed`, and by age only
  when the caller injects `now` from a source that survives restarts (a board
  without a real-time clock passes `None` and uses counts only). A `now` earlier
  than an entry's `at` expires nothing.
- `min_age` is a floor the count limit cannot override: a completed entry
  younger than it, or whose age cannot be known (no `now`, no `at`, `now` before
  `at`), is never offered for expiry. The table then fills and answers `Full`.
  Size `max_entries` for the peak: at least the most completions expected within
  `min_age` plus the most requests in progress at once.
- A table holding `max_entries` refuses a new entry with `Full`; it never evicts
  an unexpired entry to make room.
- **After a key expires, a repeat of it is a new request and will happen
  again.** Retention must be longer than the longest possible retry window, and
  every consumer's user-facing documents must say so.
- Expiry happens only through `Expire` ops, so replay is independent of time.

## Build facts

`no_std + alloc`, `#![forbid(unsafe_code)]`. Dependencies: `record-log`.
`required_capabilities.json`: `[]`. Time is a parameter.

### Space

`record-log` guarantees a compaction only if `reserve_segments` is at least the
number of segments the snapshot needs. `Store` keeps that true:

- `open` requires `max_record >= MAX_OP_LEN` (366), `reserve_segments >= 1` and
  `segments >= 2 * reserve_segments + 1`, else `BadConfig`.
- After a salvage that used a reserve segment (DQ00, "What salvage costs") a
  compaction can answer `Full`; the store then fails closed.
- A new entry is refused with `Full` unless the worst-case snapshot (every
  entry in progress counted at the size of its completion with a full outcome)
  with room for both holds set aside) still fits in `reserve_segments`. A transition of an accepted entry can
  therefore always be recorded.
- When an append answers `Full`, the store compacts and appends again.

Any log error poisons the store: the failed record may or may not be on the
medium, so every later call answers `Poisoned` until a reopen.

## Fake

`Store` over `record-log`'s `FaultyMedium`; faults as DQ00.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| ID-P1 | same key and fingerprint yields at most one `Fresh` until abandoned or expired | entry not recorded before returning `Fresh` |
| ID-P2 | a different fingerprint under a live key is `Conflict` | compares keys only |
| ID-P3 | in-progress entries survive any amount of expiry | age applies to in-progress |
| ID-P4 | replaying the op sequence reproduces the table | `apply` consults outside state |
| ID-P5 | `decode_op(encode_op(x)) == x`, and decode rejects every strict prefix | missing length check |
| ID-P6 | after a crash at any medium call, an acknowledged `begin` or `complete` is present | the medium's `sync` does nothing |
| ID-P7 | size never exceeds the limits | evicts in-progress to admit |
| ID-P8 | damage to the last record never turns an acknowledged key `Fresh` | returns before `Commit` |
| ID-P9 | after a salvage or torn tail no absent key is `Fresh` until a person clears the hold | ignores `salvaged` and `Torn` |

E3 compares against a `BTreeMap` model; ID-P6 is exhaustive over crash points.
E4: `decode_op` on arbitrary bytes (1,000,000), `Store::open` on arbitrary
media (200,000). Hostile: maximum-length keys, `at = u64::MAX`, limits of 0.
E5: the decision table and the codec round trip are Warrant candidates; the
store is `not-yet-provable`. Coverage 95%.

## Divergence from the architecture memo

`InProgress` carries a caller `Note` (a repeat submit must be able to name the
work already queued), `Complete` is an upsert carrying the fingerprint, and
`max_completed` is separate from `max_entries`.
