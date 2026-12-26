# DQ05 — `effect-ledger`: the durable record of an effect that cannot be undone

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on
[DQ00](DQ00-record-log.md), [IDM00](IDM00-idempotency-store.md),
[DIO01](DIO01-mono-clock.md). Used beside [DQ02](DQ02-durable-queue.md);
PRN32 section 2 I-1 says why.

## Purpose and guarantee

Some effects cannot be undone: paper comes out, a valve opens. Delivery
(DQ02) is at least once, so the consumer needs a durable memory of what it has
already started.

**The guarantee is at most once, with confirmation, or in doubt.** For a
message the ledger remembers (and one it has forgotten it refuses, below), an attempt is never begun while an earlier one's
outcome is unknown; it is `Done` only when somebody supplied a `Confirmation`;
and where nobody knows what happened it says `InDoubt` and waits for a
decision. It does **not** promise exactly once, and it cannot stop a consumer
that acts without a token. It trusts two claims made by the consumer: that
`NotStarted` and `Failed` mean nothing happened. A message redelivered after
the ledger has forgotten is refused `TooOld` (below), never begun again.

It knows nothing of order or delivery, and nothing of what the effect is.
`no_std + alloc`, `#![forbid(unsafe_code)]`, `required_capabilities.json`
`[]`; the log medium and the clocks are injected.

## States

```text
 (none) ─begin─▶ Began ──ended: Confirmed─────────────▶ Done
   Rearmed ─begin─┘ ├─ended: Sent──▶ Awaiting
                    ├─ended: Unknown ─┐
                    ├─lapsed, reopen ─┴▶ InDoubt
                    ├─ended: Failed{retry}, NotStarted (attempts left) ─▶ Rearmed
                    └─ended: Failed{no retry}, or no attempts left ─────▶ Dead

 resolve      from Awaiting, InDoubt        from Rearmed
   Confirm    Done                          Done
   Abandon    Dead                          Dead
   Retry      Rearmed (below attempt 255)   NotAllowed
```

`Done` and `Dead` are terminal. The other four are live, and **every live state
can be brought to a terminal one by a decision** (DQ-Q17): `Began` becomes
`InDoubt` at the next `delivered`, a passed `within` or a reopen; the rest take
`Confirm` or `Abandon` directly. No path leads from `InDoubt` or `Awaiting` to
a new attempt except `Retry`.

`max_attempts` bounds attempts that the ledger re-arms by itself: the failure or
`NotStarted` of attempt `max_attempts` (or later) ends the entry `Dead`. That
decision is written in the record, so replay does not depend on configuration.
A `Retry` may go past `max_attempts`, up to attempt 255, the largest the
counter holds.

## Retention and redelivery

`LedgerConfig` carries `retention_secs`, `max_message_age_secs` (the longest
time after publication at which the queue may still deliver a message: its
redelivery and expiry window, including dead-letter replay of the same key) and
`max_keys`. The composer supplies the first two from the queue's configuration.

**The rule: a key is forgotten only when a redelivery of that message would be
refused `TooOld`, judged by the same reference.** That reference is the
publication time the message carries, never a reading of a local clock, which
may be behind, ahead, stepped or absent.

* `Begin` carries `published` (wall seconds): when the message was **first**
  published, the same on every delivery. A later attempt never lowers it.
* A message key **completes** at the later of the wall clock at its end and its
  publication. A clock that was behind cannot make it look older than the
  message is.
* The **forgotten mark** is the latest completion of any forgotten message key.
  It is raised by the `ExpireKey` record that forgets the key (which carries the
  completion) and kept in the snapshot's `Meta`, which comes first. Only
  forgetting raises it; no clock reading does.
* For a message the ledger does **not** hold, `begin` answers `TooOld` when
  `published` is at or before the mark. This is the safety rule and reads no
  clock: a forgotten message was published at or before its completion, so at
  or before the mark.

The age limit is a second, weaker check, judged by the wall clock as it is at
the call: `begin` also answers `TooOld` when the age is `max_message_age_secs`
or more, or `published` is ahead of the clock by more than
`retention_secs - max_message_age_secs` (so that a publisher running far ahead
cannot later raise the mark past everybody else). A message without
`published` is `TooOld` once there is a wall clock or a mark. A clock that is
behind or absent therefore lets through a message that is old but **was never
held or forgotten** here; nothing this ledger did is repeated.

It cuts both ways: a clock **behind** by more than
`retention_secs - max_message_age_secs` takes a fresh message for one from the
future and answers `TooOld` until it is corrected.

* **Checked at construction:** `open` and `open_on` answer `BadConfig`, and
  write nothing, unless `retention_secs > max_message_age_secs`, so that a
  redelivery inside the queue's window is answered with how the message ended.
* A message the ledger holds (a re-armed entry) is not checked: nothing about it
  has been forgotten, and a person's `Retry` must be able to run.

**A mark left far ahead.** A single wrong reading cannot wedge the ledger: it
never raises the mark by itself. A clock that stays far ahead long enough both
to stamp a completion and to forget it (or a far-ahead publisher on such a
clock) leaves the mark above every real publication, and new messages answer
`TooOld`. Only a person lowers it: `reset_forgotten_mark()` takes a
`MarkReset` hold and then appends `MarkReset`, in that order, so a crash never
leaves the mark lowered and unheld. After it the ledger cannot tell a forgotten
message from a new one, which is why nothing begins until the person has
checked what may be redelivered and calls `clear_mark_reset_hold()`. No code
path calls it.

## The commit record, and torn or salvaged logs

`begin` appends and syncs `Began`, then appends and syncs a small
`BeganCommit` (message key and attempt) as a **separate append in its own write
unit**, and returns the token only after both. A decision from `Rearmed`
(`Confirm`, `Abandon`) is `Resolved` then `ResolvedCommit`, and `Applied` only
after both. So rot in the last record costs a commit, never the attempt or the
decision it commits.

That alone assumes only the last record can be damaged. One damaged region can
cover a record and its commit and still read as a torn tail. So, as DQ02 and
IDM00 do, **every torn or salvaged open takes a hold** (an earlier revision of
this document said a torn open needs none; that was wrong):

| Open finds | Hold | Released by |
|---|---|---|
| `Tail::Torn` | `Torn` | `clear_torn_hold()` |
| `Recovery::salvaged` (whatever the tail) | `Salvaged` | `clear_salvage_hold()` |
| (a person's `reset_forgotten_mark()`) | `MarkReset` | `clear_mark_reset_hold()` |

The ledger's first append is the `Hold` record. It turns every `Began` and
`Rearmed` entry into `InDoubt`; `Awaiting` entries stay, visibly unsettled.
While held, `begin` answers `Held` for every message and `delivered` answers
`Held` wherever it would have said `Begin`. Decisions (`resolve`) are still
taken. A person, having checked the output, clears each cause; nothing clears
one automatically, a salvage is never downgraded to torn, and holds survive
reopen and compaction. If the hold cannot be appended, `open` fails.

**Naming the run.** A token carries two names of the run that gave it out, and
`renew`, `checkpoint` and `ended` require both, else `StaleToken`:

* a **nonce** drawn at every open from the injected `NonceSource` (a random
  source; declared in `required_capabilities.json`, not granted), written in
  `Open`, in every `Began` and in the snapshot's `Meta`. 0, the last run's
  value and any value a live attempt carries are refused; with nothing usable
  `open` answers `NoNonce` and starts no run (a hold already due is taken
  first, durably).
* the log **sequence number** of the run's `Open` record.

The sequence number alone is not enough. One rotted bit in the newest segment's
header hides the whole segment from a salvage, which then issues its numbers
again (DQ00, "Numbers"), so an old token could match a later attempt.

A salvage may keep only the front of a damaged snapshot (DQ00). Snapshots
therefore write the two key tables before entries and history: no entry or
history line is ever visible without the key that stops a new attempt. A key
without its entry is answered `InDoubt`; it has no entry to resolve and stays
until the log is replaced, which is the safe side.

## API

```rust
open(medium, LogLimits, LedgerConfig, Box<dyn TimeSource>, &mut dyn NonceSource) -> (Ledger, Reopened { in_doubt, recovery })
open_on(RecordSource, LedgerConfig, Box<dyn TimeSource>, &mut dyn NonceSource)
delivered(&Key) -> Delivered            // Begin { attempt } | InDoubt | Awaiting | Ended(state) | Held
begin(Begin) -> Begun                   // Token | Blocked { by } | NotBeginnable(state) | Conflict
                                        // | TooOld | Held
held() -> Option<HoldReason>            // the most severe hold
clear_torn_hold(); clear_salvage_hold() // a person's decisions; durable
reset_forgotten_mark(); clear_mark_reset_hold() // a person's, never code's
renew(&Token); checkpoint(&Token, bytes)
ended(&Token, Ended) -> EntryState      // Confirmed | Sent | Failed { retry, reason } | NotStarted | Unknown
resolve(&Key, Resolve, Option<&EventKey>) -> Resolved   // Applied | AlreadyApplied | Conflict
maintain() -> Vec<Notice>               // WithinPassed | ConfirmationOverdue
compact(); get(&Key); entries(); awaiting(); in_doubt(&Scope)
```

`Begin` carries `message`, `fingerprint`, `scope`, `on_in_doubt`
(`Block | Continue`), `policy_rev`, `published`, `within_secs`,
`confirm_within`, `meta`.

* `delivered` is called first, for every delivery. A `Began` entry with no end
  becomes `InDoubt`, durably: the delivery proves the consumer lost track.
* `begin` is durable, commit record included, **before** the effect. It is refused if an `InDoubt` entry
  with `Block` holds the scope, if the message is not beginnable, or if the
  fingerprint differs.
* A `Token` names message, attempt and the ledger's run (`nonce` and `epoch`, "Naming the run"). `renew`, `checkpoint` and `ended` accept only the token of the
  `Began` attempt of this run; anything else is `StaleToken` and changes nothing.
* `resolve` with an `EventKey` applies that event once; a repeat answers
  `AlreadyApplied`, the key for another message or digest `Conflict`.
* `Began` records `policy_rev`; `Retry` records its `Source` (person or policy).

Errors (`LedgerError<E>`): `Log` (outcome unknown: the ledger is poisoned,
reopen), `Full`, `TooLarge`, `BadConfig`, `NotFound`,
`NotAllowed { state }`, `StaleToken`, `NoNonce`, `KeyTableFull`, `UnknownRecord`, `BadRecord`.
All but `Log` change nothing.

## Clocks

`within_secs` runs on the monotonic clock of this run, and is never early (one
extra tick, DIO01); `confirm_within` and key
retention use wall seconds. A wall clock jump never begins or ends an attempt:
it only changes when a confirmation is reported overdue, when an ended message
is forgotten, and which publications the age limit refuses. None of that can
let a forgotten message begin ("Retention and redelivery"). With no wall clock
nothing ages.

**Forgetting is by age only.** An ended message's key is
forgotten only when the wall clock is `retention_secs` past its completion, an
event key past its decision (the key tables set `min_age` and
evict nothing by count), and an event key is kept while the message it decided
is still live, so that a repeated event cannot decide twice. When a table is
full a new message is answered `Full` (a new event key, `KeyTableFull`).

## Records and space

`version u8 = 1 | type u8 | body`, little-endian, strict: nothing left over,
unknown version or type fails `open`. One record per transition: `Open`(1),
`Began`(2), `Checkpoint`(3), `Ended`(4), `Resolved`(5), `Lapsed`(6),
`ExpireKey`(7), `BeganCommit`(13), `ResolvedCommit`(14); in snapshots `Entry`(8),
`Meta`(9), `Key`(10), `History`(11); `Hold`(12: cause, set or cleared),
written when taken or cleared and kept in a snapshot while set; and
`MarkReset`(15). A
final `NotStarted` is written as a `Failed` that does not requeue. Replay applies
a record only where it is legal, else `BadRecord`.

`begin` of a new message is refused (`Full`) unless the worst-case snapshot with
it still fits in **one segment less than** the log's reserve, so compaction and
therefore every decision has room, also after a salvage has spent a reserved
segment on its mark (DQ00, "What salvage costs"). `open` refuses limits that
cannot keep that promise (`BadConfig`): `reserve_segments` is at least the
segments of the empty ledger's worst snapshot (history, both key tables and the
three holds) plus one, and each live entry at its largest needs its share on
top. A second such salvage before any compaction is not covered.
One writer per medium.

## Outcomes of `effect-machine`

A consumer built on PRN32's effect machine reports: a result as `Confirmed`,
`Sent` or `Failed`; `NotStarted` as `NotStarted`; `Cancelled` (never
performed, not to be asked again) as `Failed { retry: false }`; `Abandoned`
(never performed, but a person decides) and `InDoubt` as `Unknown`. A second
report for an attempt is `StaleToken` and changes nothing.

## Verification

A reference model runs beside the ledger; each property has a mutant that must
fail.

| ID | Invariant | Mutant |
|---|---|---|
| DQ-Q1 | an acknowledged `begin` is never lost | medium ignores sync |
| DQ-Q2 | at most one entry per message | key in a second record |
| DQ-Q3 | recovery is the state before or after the call, or `InDoubt` for a begin without its commit | two records for a transition |
| DQ-Q4 | a begun attempt is not begun again without being re-armed | `Began` recovers as re-armed |
| DQ-Q5 | terminal states never regress | stale token accepted |
| DQ-Q6 | damage is detected, never applied | silent salvage |
| DQ-Q9 | nothing begins in a scope blocked by doubt | snapshot forgets the block |
| DQ-Q10 | compaction preserves everything | snapshot drops checkpoints |
| DQ-Q11 | `Done` only with a confirmation | `Sent` recorded as `Done` |
| DQ-Q12 | an event key applies once | key in a second record |
| DQ-Q17 | from any reachable state a decision ends the entry | a re-armed entry takes none |
| DQ-Q18 | a backend that never starts reaches `Dead` | `NotStarted` never counts |
| DQ-Q19 | a message the queue can still deliver is still remembered | `retention_secs <= max_message_age_secs` accepted |
| DQ-Q20 | after a torn or salvaged open nothing begins until a person clears the hold | hold kept only in memory |
| DQ-Q21 | damage to or loss of the last record never lets an acknowledged begin or decision run again | token returned before `BeganCommit` |
| DQ-Q22 | a stepped-back clock never makes a forgotten message beginnable, also after forget, then clock step back, then replay | forgetting does not raise the mark |
| DQ-Q23 | no ended entry is forgotten before `retention_secs` | evicts by count |
| DQ-Q24 | under any sequence of clock readings (behind, ahead, jumping, absent) no message gets two tokens | a completion may precede its publication; forgetting does not raise the mark |

Faults are injected at every medium call and at the log's store seam; the
decoder, media and operation scripts are fuzzed; every state is crossed with
every operation. A process crash (unsynced bytes stay readable), a power cut
(they are lost) and rot are modelled separately and combined
(`tests/never_twice.rs`): two faults in a row, every byte rotted after a
recovery, and a seeded campaign of many lives. Sampled, not a formal proof.

## Gaps and deferred

Records are checksummed, not authenticated. `get` and `entries` on a poisoned
ledger show what was last applied, which the medium may be ahead of; nothing
can be begun until a reopen. No E5 proof. The history summary of an ended
entry does not keep who retried it. The guard's loop and policy are the
consumer's.
