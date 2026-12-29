# DQ05 — `effect-ledger`: the durable record of an effect that cannot be undone

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on
[DQ00](DQ00-record-log.md), [IDM00](IDM00-idempotency-store.md),
[DIO01](DIO01-mono-clock.md). Used beside [DQ02](DQ02-durable-queue.md);
PRN32 section 2 I-1 says why.

## Purpose and guarantee

Some effects cannot be undone: paper comes out, money moves. Delivery
(DQ02) is at least once, so the consumer needs a durable memory of what it has
already started.

**The guarantee is at most once, with confirmation, or in doubt.** For a
message the ledger remembers, an attempt is never begun while an earlier one's
outcome is unknown; it is `Done` only when somebody supplied a `Confirmation`;
and where nobody knows what happened it says `InDoubt` and waits for a
decision. It does **not** promise exactly once, and it cannot stop a consumer
that acts without a token. It trusts two claims made by the consumer: that
`NotStarted` and `Failed` mean nothing happened. A message redelivered after
`Retention` has forgotten it is new, so the ledger refuses to let that happen to
a message the queue can still deliver (below).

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

`LedgerConfig` carries `retention_secs` and `max_message_age_secs`: the longest
time after publication at which the queue may still deliver a message (its
redelivery and expiry window, including dead-letter replay of the same key).
The composer supplies it from the queue's configuration.

* **Checked at construction:** `open` and `open_on` answer `BadConfig`, and
  write nothing, unless `retention_secs > max_message_age_secs`.
* **Checked at use:** `Begin` carries `published` (wall seconds). `begin`
  answers `TooOld` for a message whose age is `max_message_age_secs` or more, or
  whose `published` time is missing while the ledger has a wall clock. Such a
  message is never begun; a person decides what to do with it. This also covers
  a queue whose messages do not expire.

## The commit record, and torn logs

`begin` appends and syncs `Began`, then appends and syncs a small
`BeganCommit` (message key and attempt) as a **separate append in its own write
unit**, and returns the token only after both. So, with DQ00's assumption that
at most the last record is lost:

* a surviving `Began` without its commit replays as `InDoubt`, **for that key
  only** (nothing ran, but the ledger does not need to know);
* a lost or torn `Began` means no token was ever returned, so nothing ran;
* a damaged `Began` followed by a valid commit is `Corrupt`, never skipped;
* damage to a commit leaves its `Began`, which replays as `InDoubt`.

A decision from `Rearmed` (`Confirm`, `Abandon`) is protected the same way:
`Resolved` then `ResolvedCommit`, and `Applied` only after both, because losing
it would leave the message beginnable. So a `Tail::Torn` open needs no
ledger-wide hold.

**Salvage does.** If `Recovery::salvaged` is true, any number of records may be
gone. The ledger's first append is **one** `SalvageHold` record: it turns every
`Began` and `Rearmed` entry into `InDoubt`, and `begin` answers `Held` for every
message until a person, having checked the output, calls
`clear_salvage_hold()`. The hold survives reopen and compaction. Nothing clears
it automatically. If it cannot be appended, `open` fails.

## API

```rust
open(medium, LogLimits, LedgerConfig, Box<dyn TimeSource>) -> (Ledger, Reopened { in_doubt, recovery })
open_on(RecordSource, LedgerConfig, Box<dyn TimeSource>)
delivered(&Key) -> Delivered            // Begin { attempt } | InDoubt | Awaiting | Ended(state)
begin(Begin) -> Begun                   // Token | Blocked { by } | NotBeginnable(state) | Conflict
                                        // | TooOld | Held
clear_salvage_hold()                    // a person's decision; durable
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
* A `Token` names message, attempt and the ledger's run (`epoch`, which rises at
  every open). `renew`, `checkpoint` and `ended` accept only the token of the
  `Began` attempt of this run; anything else is `Stale` and changes nothing.
* `resolve` with an `EventKey` applies that event once; a repeat answers
  `AlreadyApplied`, the key for another message or digest `Conflict`.
* `Began` records `policy_rev`; `Retry` records its `Source` (person or policy).

Errors (`LedgerError<E>`): `Log` (outcome unknown: the ledger is poisoned,
reopen), `Full`, `TooLarge`, `BadConfig`, `NotFound`,
`NotAllowed { state }`, `Stale`, `KeyTableFull`, `UnknownRecord`, `BadRecord`.
All but `Log` change nothing.

## Clocks

`within_secs` runs on the monotonic clock of this run; `confirm_within` and key
retention use wall seconds. A wall clock jump never begins or ends an attempt:
it only changes when a confirmation is reported overdue and when an ended
message is forgotten.

**The time floor.** The ledger persists the greatest wall time it has seen
(in `Open`, `Began` and snapshot `Meta`), and it never decreases. Every age
check and expiry uses `max(wall, floor)`, so a clock stepped back, or absent
after a reboot, cannot slip an old message past `TooOld`. `ExpireKey` carries the
time used to expire, and replaying it raises the floor to at least that, so the
forgetting is never durable without the time that justified it. With no wall clock and
no floor nothing ages.

**Forgetting is by age only.** An ended entry and its key are forgotten only
when older than `retention_secs`. No count bound ever evicts one
(`Retention::max_completed` does not apply here); when the table, live and ended
together, is full, a new message is answered `Full`.

## Records and space

`version u8 = 1 | type u8 | body`, little-endian, strict: nothing left over,
unknown version or type fails `open`. One record per transition: `Open`(1),
`Began`(2), `Checkpoint`(3), `Ended`(4), `Resolved`(5), `Lapsed`(6),
`ExpireKey`(7), `BeganCommit`(13), `ResolvedCommit`(14); in snapshots `Entry`(8), `Meta`(9), `Key`(10), `History`(11);
then `SalvageHold`(12), set or cleared, which a snapshot keeps while set. A
final `NotStarted` is written as a `Failed` that does not requeue. Replay applies
a record only where it is legal, else `BadRecord`.

`begin` of a new message is refused (`Full`) unless the worst-case snapshot with
it still fits the log's reserve, so compaction and therefore every decision has
room. `open` refuses limits that cannot keep that promise (`BadConfig`).
One writer per medium.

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
| DQ-Q19 | no message the queue can still deliver has been forgotten | `retention_secs <= max_message_age_secs` accepted |
| DQ-Q20 | after a salvage nothing begins until a person clears the hold | hold kept only in memory |
| DQ-Q21 | damage to or loss of the last record never lets an acknowledged begin or decision run again | token returned before `BeganCommit` |
| DQ-Q22 | a stepped-back clock never makes a too-old message beginnable, also after forget, then clock step back, then replay | age uses the raw wall clock; `ExpireKey` carries no time |
| DQ-Q23 | no ended entry is forgotten before `retention_secs` | evicts by count |

Faults are injected at every medium call and at the log's store seam; the
decoder, media and operation scripts are fuzzed; every state is crossed with
every operation. Sampled, not a formal proof.

## Gaps and deferred

Records are checksummed, not authenticated. The history summary of an ended
entry does not keep who retried it. The guard's loop and policy are the
consumer's.
