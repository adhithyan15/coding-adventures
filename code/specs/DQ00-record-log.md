# DQ00 — `record-log`: a crash-safe append-only record log

Parent: [PRN00](PRN00-composable-print-stack.md). Used by
[IDM00](IDM00-idempotency-store.md), [DQ02](DQ02-durable-queue.md) and
[DQ04](DQ04-durable-lifecycle.md). Status: **build**, milestone 2.

## Purpose and layer

Durability and nothing else: checksummed records, appended and synced, readable
after a crash. No Rust write-ahead log exists in the repo; `storage-core` is
`std`-only, string-keyed and atomic per key, so it cannot run on flash and
cannot commit two facts together.

**One record is the atomic unit.** A user encodes one state transition per
record and never needs a multi-record transaction.

## Medium

Append plus sync is the one primitive files and NOR flash share.

```rust
pub struct Geometry { pub segments: u16, pub segment_bytes: u32,
                      pub erased: u8 /* 0xFF or 0x00 */, pub write_unit: u16 }
pub trait LogMedium {
    type Error;
    fn geometry(&self) -> Geometry;
    fn read(&mut self, seg: u16, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error>;
    fn append(&mut self, seg: u16, offset: u32, data: &[u8]) -> Result<(), Self::Error>; // erased space only
    fn sync(&mut self, seg: u16) -> Result<(), Self::Error>;     // durability barrier
    fn erase(&mut self, seg: u16) -> Result<(), Self::Error>;    // durable on return
}
```

A medium grants exclusive access to its storage: two open logs on one medium are
not possible. `&mut M` is a medium too, so a caller can keep the value.

What recovery relies on: after a crash each write unit of an unsynced append
holds either the new bytes or still reads erased; synced bytes are unchanged;
and `erase` is **all or nothing** across a crash. A medium whose hardware can
leave a half-erased block (NOR flash) must finish the erase itself before its
first read. Media: `MemoryMedium` and `FaultyMedium` (in this crate),
`record-log-fs` ([DQ01](DQ01-record-log-fs.md)), flash (specified only).

## API

```rust
pub struct LogLimits { pub max_record: u32, pub reserve_segments: u16 }
pub struct Lsn(pub u64);                      // strictly increasing (see Numbers)
pub struct Position { pub lsn: Lsn, pub segment: u16, pub offset: u32 }
pub enum Entry<'a> { Snapshot(&'a [u8]), Record(&'a [u8]) }
pub struct Recovery { pub records: u64, pub tail: Tail, pub discarded_bytes: u32, pub salvaged: bool }
pub enum Tail { Clean, Torn, AbandonedSnapshot }

pub trait RecordReader<E> {
    fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<E>>;
}
pub trait SnapshotSource<E> {
    /// Fill `out` with the next snapshot record; false when done. May read old records.
    fn next(&mut self, old: &mut dyn RecordReader<E>, out: &mut Vec<u8>)
        -> Result<bool, LogError<E>>;
    fn placed(&mut self, at: Position);       // where the last record landed
}

impl<M: LogMedium> Log<M> {
    pub fn open(medium: M, limits: LogLimits,
                visit: &mut dyn FnMut(Position, Entry<'_>)) -> Result<(Self, Recovery), LogError<M::Error>>;
    pub fn append(&mut self, record: &[u8]) -> Result<Position, LogError<M::Error>>; // returns after sync
    pub fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<M::Error>>;
    pub fn compact(&mut self, source: &mut dyn SnapshotSource<M::Error>) -> Result<(), LogError<M::Error>>;
    pub fn free_bytes(&self) -> u64;
    pub fn into_medium(self) -> M;
    /// Explicit, lossy: keep the longest valid prefix of a Corrupt log. Reports what was dropped.
    pub fn open_salvage(medium: M, limits: LogLimits,
                visit: &mut dyn FnMut(Position, Entry<'_>)) -> Result<(Self, Recovery), LogError<M::Error>>;
}

pub enum LogError<E> {
    Medium(E),
    Corrupt { segment: u16, offset: u32 },   // damage that is not an interrupted last write
    Unformatted,                             // non-erased bytes that are not a log
    VersionUnsupported(u16),
    TooLarge, Full, Poisoned, BadGeometry, BadPosition,
}
```

## The store seam

A crate built on the log does not name `Log<M>`. It takes these two traits, so
that failures can be injected at its own boundary and not only at the medium.

```rust
/// A log that is not open yet.
pub trait RecordSource {
    type Error;
    type Store: RecordStore<Error = Self::Error>;
    fn geometry(&self) -> Geometry;
    fn limits(&self) -> LogLimits;
    fn replay(self, visit: &mut dyn FnMut(Position, Entry<'_>))
        -> Result<(Self::Store, Recovery), LogError<Self::Error>>;
}
/// An open log. `Ok` from `append` means durable.
pub trait RecordStore {
    type Error;
    fn append(&mut self, record: &[u8]) -> Result<Position, LogError<Self::Error>>;
    fn read(&mut self, at: Position, out: &mut Vec<u8>) -> Result<(), LogError<Self::Error>>;
    fn compact(&mut self, source: &mut dyn SnapshotSource<Self::Error>)
        -> Result<(), LogError<Self::Error>>;
    fn free_bytes(&self) -> u64;
}
pub struct LogSource<M: LogMedium> { pub medium: M, pub limits: LogLimits }  // Store = Log<M>
```

The contract a user may rely on: replayed and read bytes are the bytes
appended; `Full` from `append` wrote nothing; any other error from `append` or
`compact` leaves the outcome **unknown**, and the user stops writing and
reopens.

The fake `FaultyRecordStore` (feature `fake`) wraps any source or store and
follows a `FaultPlan<StoreOp, StoreEffect<E>>`:

| Effect | Meaning |
|---|---|
| `Fail(LogError)` | refused: nothing happened |
| `LostReply(LogError)` | `append` or `compact` happened, then the error: the outcome is unknown to the caller |
| `Damage { record, byte }` | a replayed or read record comes back with one byte changed (breaks the contract on purpose) |
| `Omit { record }` | replay loses a record (likewise) |

## On-medium format

All integers little-endian. CRC-32 (IEEE, reflected polynomial `0xEDB88320`,
init and xor-out `0xFFFFFFFF`) is implemented in the crate (the repo has no CRC
crate and none is on the allowlist).

```text
segment header (40 bytes)
   0  magic "RLG1"          4  version u16 = 2      6  flags u16 (bit 0 SNAPSHOT,
                                                       bit 1 FIRST of a snapshot,
                                                       bit 2 SALVAGED)
   8  generation u64       16  prev_generation u64 (0 = none)
  24  prev_valid_end u32   28  lsn_floor u64 (highest number issued when written)
  36  header_crc u32 over bytes 0..36
record
   0  length u32 (payload)  4  kind u8 (1 DATA, 2 SNAP_PART, 3 SNAP_END, 4 MARK)
   5  zero [3]              8  lsn u64
  16  head_crc u32 over (segment generation u64, bytes 0..16)
  20  payload[length]
  20+length  crc u32 over (bytes 0..20 and payload)
  pad with zero to a multiple of write_unit
```

A record never spans segments. A segment's `generation` is its predecessor's
plus one (`prev_generation` is that predecessor, or 0 for the first), so stale
bytes left in a segment from an earlier use can never validate. A number can
come round again only after the segment that had it was erased.
`SNAP_END` and `MARK` have empty payloads. A `MARK` record belongs to no one: it
may stand anywhere in LSN order, is never replayed and is not a record for the
purpose of `Tail::Torn` or `salvaged`. A segment must hold its header, a `MARK`
and one record of `max_record` bytes, else `BadGeometry`. A header position whose bytes all equal the
erased value marks the end of a segment.

## Open and recovery

The whole medium is analysed before anything is erased or replayed; a log
found to be `Corrupt` is left untouched.

1. Read every segment header. Fully erased segments are free. A segment with
   non-erased bytes and no valid header is free only if it is the interrupted
   creation of a segment: nothing non-erased after the (padded) header, and each
   magic and version byte either erased or correct. At most one such segment
   can exist. Otherwise `Corrupt`. With no valid header anywhere, an
   interrupted creation means a new log (a crash during the very first append);
   anything else non-erased is `Unformatted`.
2. The **base** is the `FIRST` segment of the newest snapshot that ends in a
   valid `SNAP_END`; with no such snapshot it is the oldest segment, which must
   have `prev_generation` 0 (else something older is missing: `Corrupt`).
3. Walk generations in order. A missing generation is `Corrupt`, as are
   snapshot records outside a snapshot, data records inside one, and LSNs that
   do not increase.
4. Each header records where its predecessor's valid data ended
   (`prev_valid_end`): data beyond it was discarded by an earlier recovery and
   stays discarded; data shorter than it is `Corrupt`.
5. In a non-newest segment every record before `prev_valid_end` must validate,
   else `Corrupt`. In the newest segment the first invalid record is either a
   **torn tail** (the interrupted, never-acknowledged last append) or damage. If
   a complete valid record with a higher LSN follows it, it is damage: `Corrupt`.
   The search scans at `write_unit` steps, skipping the whole extent of any
   record whose `head_crc` holds (including the bad one). Otherwise it is
   `Tail::Torn`.
6. A snapshot with no `SNAP_END` at the end of the log is an interrupted
   compaction (`Tail::AbandonedSnapshot`) and is erased, but only if the state
   before it is still present. If its predecessor is gone, compaction had
   finished (old segments are erased only after `SNAP_END` is durable), so
   `SNAP_END` has been damaged: `Corrupt`.
7. Everything outside the log (older segments, the abandoned snapshot) is
   erased, newest first. Newest first matters: it removes the predecessor
   before anything else, so rule 6 can rely on it.
8. The newest segment is synced before anything is replayed, so that nothing a
   caller sees can later be lost from a cache.
9. After a torn tail the log never appends to that segment again; it starts a new
   one. (Flash cannot reprogram a partly written area; files follow the same rule
   so both behave alike.) The new header's `prev_valid_end` makes the discard
   permanent.

The medium may answer differently the second time it is read. A record that
passed analysis and no longer validates during replay is `Corrupt`, never
stepped over, and every payload delivered (by replay or `read`) has its checksum
verified over the bytes actually returned.

A record longer than the current `max_record` (the limit was lowered) is still
replayed. `open` checks payload CRCs in small pieces, so a damaged length never
causes a large allocation.

Residual limits, stated rather than hidden: a bit flip in the very last
acknowledged record cannot be told from a torn write and is discarded with
`Tail::Torn` (rot in a segment header is never read as a torn record: a header
with bytes after it is `Corrupt`, or `Unformatted` if no valid header remains, and
an `Unformatted` medium is not salvaged); a payload crafted to look like a record can turn a torn tail into
`Corrupt` (fail closed, never applied). CRC-32 detects accidents, not tampering.

**What `Tail::Torn` relies on.** One assumption: **at most the last record is
lost**. At most one append is unsynced, each record starts on a fresh write
unit, a write that was never acknowledged does not damage synced ones, and
damage followed by a valid record is `Corrupt`. A medium that silently loses
more than its newest acknowledged record (a lying flush, a rolled-back image,
or a sector rewrite that destroys its neighbour) is outside it.

**What a user must do with `Tail::Torn`.** The discarded record may have been
acknowledged. A user that guards an irreversible effect must never run it again
on the strength of the replayed state. It does so in one of two ways: it follows
every record that permits or forbids an effect with a **commit record** and
acknowledges only after both, so that the record lost is never an acknowledged
decision on its own ([DQ05](DQ05-effect-ledger.md),
[IDM00](IDM00-idempotency-store.md), PRN24's intake log); or it holds, for a
person, everything the lost record could have concerned
([DQ02](DQ02-durable-queue.md), [PRN09](PRN09-print-queue.md)). So that a crash
cannot lose the warning before a holding user has made its hold durable, `open`
keeps reporting `Tail::Torn` until a record has been appended after the discard:
a newest segment with no record, whose predecessor holds bytes beyond
`prev_valid_end`, is still torn. Such a user's **first** append after a torn
open is one single record that holds everything it needs to hold.

While the discard is unanswered (discarded bytes remain in the log and no record
follows them, looking back from the newest segment over segments that hold no
record), `Tail::Torn` outranks `Tail::AbandonedSnapshot`. A compaction writes
records and so also ends the warning: a guarding user appends its hold before
anything else, a `compact` included.

`open_salvage` cuts the log at the first damage and erases what follows. If
damaged bytes remain in the last kept segment, it fences them off with a new
segment header. If that segment keeps no valid record at all, it is erased and
the new header takes its place, linked to the segment before. A damaged snapshot
with no older state behind it keeps its readable part, closed with a new
`SNAP_END`. A log whose beginning is lost has an empty valid prefix.
`Recovery::discarded_bytes` reports what was dropped. `Unformatted` and
`VersionUnsupported` media are never salvaged.

**A salvaged log counts as torn, or worse, for every guarding user**: any
number of records may be gone, so commit records prove nothing about the ones
that are missing. **A log is salvaged while no `DATA` record follows the newest
segment header flagged `SALVAGED`** (flags bit 2); segments started while it is
salvaged, a compaction's included, carry the flag. Records that salvage or
recovery write themselves do not clear it. So `Recovery::salvaged` is true from
`open_salvage` and from every later `open` until the caller's next `append`, and
a crash cannot turn a salvaged log into a clean one. A guarding user that sees
`salvaged` takes its **salvage hold** as its first append, however the log was
opened: [DQ05](DQ05-effect-ledger.md), [DQ02](DQ02-durable-queue.md),
[PRN09](PRN09-print-queue.md), [IDM00](IDM00-idempotency-store.md) and PRN24's
intake log. No guarding user opens through salvage without that hold.

### Writers, room and order

1. **Only three writers start a segment**: `append` (leaving at least
   `reserve_segments` erased), compaction (which may use any erased segment) and
   salvage's mark. `open` never starts one.
2. **A crash costs no room.** An unfinished segment header or an abandoned
   snapshot is erased by the next `open`; a segment whose creation completed is
   the active one, and the next record goes into it.
3. **The mark** is one flagged header carrying the number floor, synced, and then
   a **seal**: a `MARK` record after it. Any non-erased byte after a flagged
   header with no data counts as the seal, torn or not. A retry reuses such a
   mark. A second one is written only if the first lacks room for what is still
   missing (a higher number, or a damaged snapshot's `SNAP_END`). The seal gives
   a damaged header bytes beyond its own end, so a sealed header that rots can
   never pass for an interrupted creation: it is foreign, and the log is
   `Corrupt`.
4. **Durable before erase.** Salvage syncs every kept segment, then writes the
   mark and seal (and the `SNAP_END` of a damaged snapshot), and only then
   erases, newest first. `open` likewise syncs every kept segment before it
   erases anything (a process that died between an append and its sync leaves
   bytes a later power cut can still take), and completes a missing seal in
   place before erasing.
5. A flagged segment with no `DATA` record can be followed only by a flagged
   segment, and if it is entirely empty (no record and no discarded bytes) only
   by a flagged compaction (its `FIRST` segment). Anything else was written
   before the salvage and would clear the mark with old records: it is `Corrupt`
   to `open`, and salvage cuts it.
6. With no erased segment, salvage may erase and reuse, after syncing what it
   keeps, either of two segments it drops anyway:
   - the remnant of an interrupted segment creation, only if it is the sole such
     remnant or there is other damage, so that erasing it cannot by itself make
     the log openable;
   - the newest segment of an unfinished snapshot, holding only snapshot parts,
     only if `open` would still refuse the medium without it and every number it
     remembers is remembered elsewhere. A crash before the mark is then still
     not a clean open.
7. With no valid prefix, the mark has `prev_generation` 0, `prev_valid_end` 0 and
   the newest valid generation plus one; a retry reuses a non-snapshot flagged
   segment of that shape that holds at most its seal. Between two segments of
   equal generation, which only an interrupted salvage leaves, the flagged one is
   taken first.

### Numbers

Every header stores `lsn_floor`, the highest number issued when it was written.
The next number is one more than the highest floor or record number of the kept
log. **Acknowledged numbers are never issued again**: those returned by a
successful `append`, those of the records of a completed compaction, and those of
anything readable when a salvage ran (the mark's floor is above them, the dropped
ones included). The one exception: numbers passed to `placed` by a compaction
that did not complete may recur if the log is opened again before any segment
start or append has happened; no second crash is needed, a clean drop and reopen
is enough. Those positions were never valid. Numbers hidden by rot cannot
be recovered. A number or generation running out is found before the first write
or erase, so `Full` leaves the medium unchanged.

### What salvage costs

A salvage that erases any segment (a later one, or a damaged one with nothing
worth keeping) costs no segment net. Otherwise it costs one, for the mark.
Compaction is therefore guaranteed across one such salvage per compaction cycle
only if `reserve_segments` is at least the number of segments a snapshot needs
**plus one**. A second salvage that erases nothing, before any compaction, may
take the reserve: access to the data comes first.

**No room for the mark.** Salvage fails closed: `Full`, with the medium
unchanged. It needs one segment that is erased, or one that rule 6 lets it
erase. The mark is written before a damaged segment with nothing worth keeping
is erased, so that segment's room does not count. With no erased segment and no
remnant of a segment creation, the answer is `Full` when:

- there is no unfinished snapshot (for example the reserve was already taken by
  an earlier salvage, or was the segment that rotted);
- the damage is provable only from the unfinished snapshot's header (it is the
  last record of the segment just before it);
- the unfinished snapshot's numbers, or the proof of the damage, would be lost
  with its newest segment for any other reason (for example a rotted header that
  hides higher numbers);
- a damaged snapshot's `SNAP_END` must be rewritten and its write tore in the
  only free segment.

`Full` is also the answer when sequence numbers or generations run out, and when
a reused mark has room for one record but needs two. To recover, copy every
segment to a medium of the same segment size with more segments (the count is not
stored on the medium) and salvage there.

A version 1 header (32 bytes, checksum over bytes 0..28) is recognised and
reported as `VersionUnsupported(1)`; nothing is changed.

## Append, poison, compaction

- `append` returns only after `sync`. A segment header is likewise synced before
  any record follows it, and every snapshot record before the next, so **at
  most one append is ever unsynced**; reordering can then only tear the last
  write. Any `append`, `sync` or `erase` error
  **poisons** the log: every later call fails with `Poisoned` until reopen,
  because after a failed sync the state of the medium is unknown. The record of a
  failed append may or may not be there after reopen.
- `Full` is returned when fewer than `reserve_segments` erased segments would
  remain. Compaction may use the reserve, so it is always possible, however many
  crashes came before, provided the reserve has at least as many segments as a
  snapshot of the live state needs (torn tails waste space in appendable
  segments, never in the reserve); see What salvage costs for the extra one.
- `compact` writes the snapshot into new segments flagged `SNAPSHOT`, ends with
  `SNAP_END`, syncs, and only then erases older segments. A crash at any point
  leaves either the old chain or the complete new one. A snapshot always starts a new segment; any
  failure after that first write (including `Full` or an error from the source)
  poisons the log, and reopening restores the old state. A snapshot of any size is
  many records; it is never held in memory at once. `Position`s from before a
  compaction are invalid afterwards (`BadPosition`).

## Build facts

`no_std + alloc`, `#![forbid(unsafe_code)]`. Dependencies: `fault-plan` (feature
`fake`). `required_capabilities.json`: `[]` (all I/O is the injected medium).

## Fake

```rust
pub enum MediumOp { Read, Append, Sync, Erase }
pub enum MediumEffect {
    CrashBefore, CrashAfter,            // the medium dies; every later call fails
    TornAppend { keep: u32 },           // prefix in the cache, unsynced, then crash
    LoseUnsynced,                       // crash that drops everything since the last sync
    FlipBit { offset: u32, bit: u8 },
    ReadError, SyncError, Full,
}
```

`FaultyMedium::reboot()` returns the persisted bytes as a fresh medium. It
models synced and unsynced bytes separately, and can keep an arbitrary subset of
unsynced write units (reordering).

## Owner-only files

Every host adapter of `LogMedium` that uses a file system creates its
directories with mode 0700 and its files with mode 0600, whatever the umask, and
refuses an existing directory or segment that group or others can read or write.
Each adapter has a test that creates a log under a permissive umask and checks
every mode.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| RL-P1 | every record whose `append` returned `Ok` is replayed after any crash | returns before `sync` |
| RL-P2 | replay is a prefix of the appended sequence, plus at most the one in flight | skips a bad record and continues |
| RL-P3 | no replayed record differs from an appended one | CRC not checked |
| RL-P4 | damage followed by valid records is `Corrupt`, not truncation | treats every bad record as a torn tail |
| RL-P5 | LSNs strictly increase across reopen and compaction | counter restarts |
| RL-P6 | after a crash at any point in `compact`, replay equals either the old or the new state | erases before `SNAP_END` is synced |
| RL-P7 | reopen after reopen is idempotent | recovery appends into a torn segment |
| RL-P8 | a failed `sync` poisons the log | continues after the error |
| RL-P9 | stale bytes of a reused segment never validate | generation left out of CRC |

The properties are in-crate tests; each mutant is a private switch on the real
code (all sound in production, not settable from outside the crate).

RL-P1, P2 and P6 are **exhaustive over crash points**: for every medium call
index and every crash effect, on runs that include segment rollover and
compaction. E4: (a) `open` on arbitrary bytes never panics, 1,000,000 cases;
(b) operation sequences with fault plans, 200,000 (both counts in the release
run; the debug run does a tenth). Hostile: absurd `length`,
zero or one segment, `write_unit` of 0, segment smaller than header plus record
(`BadGeometry`), LSN near `u64::MAX`. E5: CRC-32 table against the bitwise
definition as a DRAT-checked miter (`proved-over-model`); record bounds
arithmetic as a Warrant candidate; recovery itself `not-yet-provable` (covered
by exhaustive crash enumeration). Coverage 95%.

## Build order

`MemoryMedium` and format codec; append and replay; `FaultyMedium`; recovery
rules 1 to 6; compaction; salvage.

## Divergence from the architecture memo

Recovery fails closed on damage that is not a torn tail instead of discarding
everything after it; `compact` streams records from a source instead of taking
one byte slice; `read` by `Position` and `open` with a visitor are added.

Found while building, and folded into the rules above: the `FIRST` header flag
(adjacent or partly lost snapshots were otherwise ambiguous); newest-first
erasing and rule 6 (a rotted `SNAP_END` must not cost the only copy of the
state without saying so); at most one unsynced append; the all-or-nothing
`erase` contract; a torn first header is a new log, not `Unformatted`; the
condition on the reserve.
