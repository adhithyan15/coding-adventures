# DQ02 — `durable-queue`: durable publish/subscribe (revision 2)

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on
[DQ00](DQ00-record-log.md), [IDM00](IDM00-idempotency-store.md),
[DQ03](DQ03-schedule-policy.md), [DIO01](DIO01-mono-clock.md). Followed by
[DQ04](DQ04-durable-lifecycle.md). PRN32 sections 1A, 1C and 1D say why.

**Revision 2.** Revision 1 did two jobs: delivery, and guarding an effect that
cannot be undone. This crate now does the first only. The second moved, with
its tests, to `effect-ledger` (below).

## Purpose

Messages that survive crashes and are delivered until somebody says they
arrived. A **publisher** puts an opaque payload on an opaque **topic**; every
**subscription** of that topic is offered it under a **lease**, again and again
until it is acknowledged, dead-lettered or withdrawn.

**An in-doubt delivery is not repeated by itself.** A lease that ends without an
answer (it expired, or the process stopped) leaves it unknown whether the work
was done, so by default the delivery is held (`Lapsed`) until a caller calls
`unhold`. A topic may opt in to `LapsePolicy::Redeliver`, which is **at least
once**: the message is offered again and the consumer must cope with doing it
twice. The queue never promises "once", does not know what a message means, who publishes or who reads, or whether anything happened because
of it. "At most once, with confirmation, or in doubt" is a property of an effect
guarded by `effect-ledger`
([DQ05](DQ05-effect-ledger.md)), never of this queue.

## Words

| Word | Meaning |
|---|---|
| topic | 1..=32 opaque bytes: a destination |
| subscription | a durable name (1..=32 bytes) on a topic. Consumers of one subscription compete by lease; each subscription gets every message |
| delivery | one message for one subscription, with its own state |
| lease | the right to acknowledge one delivery, for a while |
| fence | a number in every lease that only rises for that message |
| compact key | 1..=32 opaque bytes a publisher may attach with a sequence: latest wins, and only one is out at a time |

## Life of a delivery

```text
publish ─▶ Waiting ──claim_next──▶ Leased ──ack──▶ Acked
             ▲  ▲                    │   └─ack (key held)─▶ Owned ──complete──▶ Acked
   unhold ───┘  └──release, lapse ───┘
                 (lease expiry, reopen: held Lapsed unless Redeliver)
 Waiting/returned ──newer sequence of its key──▶ Superseded
 Waiting/returned ──expired, or too many failed leases──▶ Dead ──replay, discard
```

A message stays until every delivery is `Acked`, `Superseded` or `Discarded`;
it then ends `Acked` (if any delivery was acked), else `Discarded`, else
`Superseded`. `cancel` ends it `Cancelled`. A `Dead` delivery keeps its
message: **nothing is dropped silently**.

A message published to a topic with no subscription waits (a delivery with no
name). The first `subscribe` of that topic adopts every such waiting message.
A later subscription does not receive what was published before it.

## Publishing

```rust
pub struct Publish<'a> { pub key: Key, pub fingerprint: Fingerprint,  // a retry is not a second message
    pub topic: TopicId,
    pub priority: Priority, pub deadline: Option<WallSecs>, pub cost: Cost, // order within the topic (DQ03)
    pub expires: Option<WallSecs>,             // deliver-by
    pub latest: Option<(CompactKey, u64)>,
    pub meta: &'a [u8], pub payload: &'a [u8] }
pub enum Published { New(MessageId), Duplicate(MessageId, MessageState), Conflict, Superseded }
```

Publish dedupe is by key and fingerprint (IDM00), under `Retention`; the key
completes when the message ends.

**Latest wins (G2).** Per (topic, compact key) the queue remembers the highest
sequence seen. A publish with a lower one is refused (`Superseded`, nothing
written). The record that accepts a higher one also supersedes every `Waiting`
delivery of a lower one; a `Leased` or `Owned` one is left to its holder, and
is superseded if it comes back unacknowledged. This is an economy only: the
queue never stops an effect. A retried publish key is answered `Duplicate`
before the sequence is looked at.

**One out per key (G14).** For one subscription, at most one message of a
compact key is `Leased`, `Owned` or in doubt (held `Lapsed`, `Torn` or
`Salvaged` and not yet ended, a dead letter included: its consumer may still
be at work, so the key stays busy until `unhold` or `discard`). `claim_next`
passes over the others and
takes the next eligible message. A topic says when `ack` frees the key:

```rust
pub enum KeyRelease { OnAck, OnComplete }
```

With `OnComplete`, `ack` of a keyed message leaves the delivery `Owned` and
only `complete(id, subscription)` frees the key: for a handoff, where the
acknowledgement means "it is mine now" and the end comes later. `complete` of
an `Acked` delivery succeeds and writes nothing. Unkeyed messages are never
`Owned`. The record carries the decision, so replay does not depend on
configuration.

`cancel`, `reprioritize` and `transfer` are the publisher's, each one record,
for undelivered messages: `cancel` and `transfer` are refused unless every
delivery is `Waiting`; `reprioritize` is refused while any is `Leased`.
`transfer` gives the message the new topic's subscriptions, and refuses a
keyed message older than the new topic has seen. `cancel` of the newest of a
key does not revive an older one.
A delivery given back is still undelivered for `transfer`, but what happened to
it travels: every new delivery starts with the most failed attempts, the
strongest hold and the latest fence of the old ones, so a move is not a way
round `max_attempts`. `cancel` is refused once any delivery has been leased (or
may have been): the message is then not reported withdrawn.

## Subscribing

```rust
pub fn subscribe(topic, name);                         // durable, idempotent
pub fn claim_next(topic, name, &ClaimOptions) -> Claim; // lease length per claim
pub fn renew(token);  pub fn ack(token);  pub fn release(token, Option<HoldReason>);
pub fn unhold(id, name);  pub fn complete(id, name);
pub enum HoldReason { Backoff, Torn }     // recorded with the hold, shown to callers
pub struct ClaimToken { pub id: MessageId, pub subscription: SubscriptionId, pub fence: u64 }
pub enum Claim { Message(Claimed), Empty, NoneEligible { scan_limited: bool }, AtCapacity }
```

A policy that panics while the queue indexes a change leaves the queue
poisoned (reopen). `stuck(topic, name)` names a message whose re-ranking never
finished (DQ03 offers it last).

Order within a topic is the injected DQ03 policy's: priority, then publish
order (or whatever the policy says). The consumer never learns why. `Empty`
means nothing is waiting to be offered (a held delivery is not);
`NoneEligible` means something is, but it is backing off, its compact key is
occupied, or the options exclude it.
`max_in_flight` bounds the leases of one subscription.

**Fencing.** A claim record carries the fence, one more than the last for that
message, and it survives reopen, compaction and transfer. `ack`, `renew` and
`release` are accepted only for the lease with the **current** fence while that
lease stands; anything else is `StaleClaim` and changes nothing. A lease that
expired or ended at reopen is over even if nobody else has claimed yet.

**When a lease is over.** From the instant its deadline is reached on the
monotonic clock (the deadline is DIO01's `Wait::after`, which is never early:
one tick past reading plus length; back-off uses the same rule), whether or not `maintain` has run: `ack`, `renew` and `release`
check the deadline themselves and write nothing. The `LeaseExpired` record (one
failed attempt, backoff) is written by the next `claim_next` of that topic or
`maintain`. Until then views still read `Leased`, and `cancel`, `reprioritize`
and `transfer` treat it so. `ack`
repeated with the fence that was accepted succeeds and writes nothing (a lost
reply gets the same answer), after reopen too, for as long as the message or
its history summary is kept.

## Three timers

Never one "TTL".

| | Set by | Clock | When it passes |
|---|---|---|---|
| lease | the subscriber, `ClaimOptions.lease` (else `QueueConfig.lease`); `renew` restarts it | monotonic | refused at once; `claim_next` or `maintain` returns the delivery to `Waiting` (held `Lapsed` unless the topic redelivers); one failed attempt |
| expiry (G11) | the publisher, `expires` | the queue host's wall clock; with none nothing expires | checked in `maintain` and `claim_next`; an `Expire` record moves `Waiting` deliveries to `Dead(Expired)`. A lease in force stays and may `ack`; if it ends without, `Dead(Expired)` |
| attempts (G13) | the topic: `max_attempts`, `backoff` | monotonic | each lease that ends without `ack` or a clean `release` counts (expiry, or reopen). At the maximum an `Exhaust` record makes it `Dead(TooManyAttempts)`. Before that it is not offered again for `backoff * 2^(failures-1)` (at most 64 times); after a reopen the wait starts again |

## Dead letters (G12)

One list per topic: `dead(topic)` gives message, subscription, reason, failed
attempts and time. A dead letter leaves only by a person:

* `replay(id, subscription, Replay { key, fingerprint, expires })` is a **new
  publish** (new key and id, `replay_of` records the old one) that discards the
  dead delivery, in **one record**. It goes to the topic's subscriptions of
  now. Repeating it is `Duplicate`. A keyed message older than the newest is
  `Superseded`.
* `discard(id, subscription)`.

## Records

`version u8 = 2 | type u8 | body`, strict; an unknown type or version fails
`open` (revision 1 logs are refused, not misread). One record per transition:
`Open`, `Publish` (also replay), `Subscribe`, `Claim`, `Release`, `Unhold`,
`Ack`, `Complete`, `Cancel`, `Reprioritize`, `Transfer`, `LeaseExpired`,
`Expire`, `Exhaust`, `Discard`, `ExpireKey`, `TornHold`; and in snapshots `Message`,
`Meta`, `Key`, `History`, `Subscriber`, `Latest`.

The state after replay is a pure function of the records. Applying a record
where it is not legal is `BadRecord`. Replay never runs a policy.

## Configuration, space, errors

`TopicPolicies` gives each topic its `TopicSettings` (`max_in_flight`,
`max_attempts`, `backoff`, `key_release`, index bounds) and policy, injected
at open. `QueueConfig` bounds messages, topics, subscriptions per topic,
compact keys, meta, payload, history, key retention, and the default lease.
Compact keys and their highest sequence are never forgotten; a new one past
the bound is `Full`. Subscriptions cannot be removed.

As in revision 1: a publish is refused (`Full`) unless the worst-case snapshot
with it still fits the reserve; `open` refuses a configuration that cannot
keep that promise (`BadConfig`), and after replay, one whose reserve cannot
snapshot **what the log actually holds** (`NoRoom`, nothing written), with
every limit taken as the larger of the configuration and the contents. The log
exposes no free-segment count, so segments a salvage consumed are not checked:
size `reserve_segments` one larger where salvage must be followed by
compaction (DQ00). Validation errors change nothing; a log error
poisons the queue until reopen; every method validates fully before appending.
**Topic settings** come from outside the log, so `open` checks them against what
the log holds before writing anything: for every topic with a message,
`max_attempts` is at least 1, the index bounds are valid and `capacity` holds
those messages; otherwise `BadConfig` and the medium is unchanged. A limit of 0
never dead-letters anything; if settings turn unusable while running,
`claim_next` of that topic answers `BadConfig`.
The owner tag (`claim_owner`, write-once, DQ-Q13) is kept by every snapshot,
with the losses. If a queue has no tag and a loss is unacknowledged, the tag
may be what was lost: `claim_owner` answers `LossUnacknowledged` until
`acknowledge_losses`.
One writer per queue.

## Order parity (G5)

DQ03 gains `DueWindow { window_secs }`: messages whose deadline is within the
window (or past) go first, by deadline then priority; then the rest by
priority; ties by publish order. A signed priority maps to
`priority + 32768`. `Q::order_matches_the_frozen_scenario` checks the order of a scenario frozen here, before and after a forward jump of the wall
clock. Within one run the queue's ordering time never goes backwards.

## After a torn or salvaged log

`open` returns the log's `Recovery` to the caller. After `Tail::Torn` or
`salvaged` ([DQ00](DQ00-record-log.md)) records are gone, and a lost `Cancel`,
`Discard` or `Ack` would bring a finished message back as ready. So **every
unsettled delivery** (waiting, leased, owned or dead) is put on hold, with
reason `Salvaged` after a salvage and `Torn` otherwise, shown as `hold` on
`DeliveryView` and `DeadLetter` and listed by `held()`. It is not offered or
replayed until someone calls `unhold`. A consumer that guards an effect must not
unhold it automatically; a person, or its own ledger
([DQ05](DQ05-effect-ledger.md)), decides. Holds are ordered
`Backoff < Lapsed < Torn < Salvaged` and only ever replaced by a stronger one.

While held for any reason but `Backoff`, a delivery also is not moved (`transfer` is refused) and
not superseded by a newer sequence of its compact key: it stays in sight, and
`unhold` then applies latest-wins. It may still be ended on purpose
(`complete`, `discard`). A `Backoff` hold ends by itself when a delivery stops
waiting.

The loss itself is also remembered, even when nothing was unsettled:
`losses()` gives its cause, the bytes discarded and the epoch, at most one
entry per cause, until the caller calls `acknowledge_losses` (the holds stay).

**Recording it.** The log stops reporting a loss once something is written to
it, so the first thing written is a **compaction** whose snapshot carries the
loss and the holds. Compaction is all or nothing: if it fails, `open` fails,
nothing has been appended and the next `open` hears the loss again. It also
proves the space is there, which after a salvage (which may use up reserve
segments) cannot be computed: `NoRoom` rather than a late `Full`.

**A damaged snapshot** may keep messages and lose their publish keys, which
come last in it. After a loss each surviving message takes its key again from
its own record, and a key waiting for a message that is gone is dropped.
Keys of ended messages may still be missing, so a publisher's retry can arrive
as a new message: the consumer's ledger takes its own salvage hold.

`open` gives back every lease that was out. For topics that redeliver it writes
one `LeaseExpired` record each before the `Open` record; an open interrupted
between two is finished by the next one.

## Incarnations: ids from another past

A loss can roll the message counter and fences back, so an old
`ClaimToken{id: 1, fence: 1}` could otherwise acknowledge a different message
published later, and `cancel` or `complete` by id could hit it too. Every
`MessageId` (and so every token) is therefore `number` plus `incarnation`.
A new queue draws its incarnation from the injected `NonceSource` before its
first write (so a replaced medium never honours the old one's tokens), and
every `open` that reports a loss draws another and stores it with the loss. An
id or token of another incarnation is refused (`StaleIncarnation`, also from
`get`). Callers list the messages again; a publisher's retry answers
`Duplicate` with the current id. Without a usable value (`NoNonce`: none, 0 or
the current one) `open` writes nothing. Numbers therefore never go down within
an incarnation. The source must be the operating system's random numbers; the
queue reads none itself.

## Crash testing

`tests/crash_sweep.rs` faults a life at every medium call, then cuts the power
(at once, or after a second crash during recovery), then rots every byte of the
recovered medium: nothing told is lost, nothing acknowledged is offered again,
and after lost records nothing unsettled is offered before `unhold`.

`tests/random_lives.rs` runs seeded lives in which faults, crashes, power cuts
and rot follow one another on one medium: nothing told is silently lost,
nothing in doubt is offered again, and no token from before a loss acts.

`tests/no_test_hooks.rs` checks that the deliberate defects used by the
mutants below exist in test builds only.

`src/lease_tests.rs` interleaves two workers (claim, ack, renew, release,
sleep, maintain, reopen) and requires that no message has two owners, a lapsed
token changes nothing and draining loses nothing; its mutant lapses only in
`maintain`. It also faults every append and sync of the lapsing `claim_next`.

A reference model (`src/harness.rs`) runs beside the queue. Each invariant has
a property of random scripts with a fault at a random medium call, which must
fail for its mutant (`src/property_tests.rs`). `tests/fault_matrix.rs` puts
every crash effect at **every** medium call of a script that reaches expiry,
both kinds of dead letter, `replay`, `discard` and `complete`: the recovered
state is the model's before or after the call (or between two records of a call
that writes several: `claim_next` and `maintain`). `tests/exhaustive.rs` is
the table of delivery states against operations. A failed `payload` read, also
inside `replay` before it writes, does not poison the queue.

| ID | Invariant | Mutant that must fail |
|---|---|---|
| DQ-Q1 | an acknowledged `publish` is never lost | acknowledges before sync |
| DQ-Q2 | at most one message per publish key | idempotency op as a second record |
| DQ-Q3 | recovered state is before or after the call | two records for one transition |
| DQ-Q5 | ended messages never regress; a stale token changes nothing | late `ack` accepted with an old fence |
| DQ-Q6 | damage is detected, never applied | silent salvage |
| DQ-Q7 | priority and deadline change together | two records |
| DQ-Q8 | claim order after reopen follows recovered values | index keeps the published priority |
| DQ-Q9 | a held delivery is never claimed | snapshot drops the hold |
| DQ-Q10 | compaction preserves state, order, keys, fences and ids | snapshot drops priority |
| DQ-Q13 | the owner tag survives | snapshot drops the tag |
| DQ-Q14 | the count of failed attempts survives; a poison message ends in dead letters | snapshot drops the count |
| DQ-Q15 | at most one message per compact key is out per subscription | claim ignores the key |
| DQ-Q16 | fences only rise | snapshot resets the fence |

DQ-Q4, Q11 and Q12 are about effects and are now `effect-ledger`'s (DQ05).

Named tests: `Q::a_lease_that_expires_mid_work_redelivers` (a `Redeliver` topic),
`Q::a_lost_renewal_is_a_stale_lease_not_a_second_holder`,
`Q::a_message_that_expires_while_leased_is_settled_by_its_holder`,
`Q::expiry_follows_the_queue_hosts_clock`,
`Q::a_poison_message_goes_to_dead_letters_and_the_topic_moves_on`,
`Q::a_replayed_dead_letter_is_a_new_publish`,
`Q::a_sleeping_consumer_is_fenced_off`,
`Q::one_message_per_key_is_out_at_a_time`,
`Q::order_matches_the_frozen_scenario`.

`ARCH::the_queue_only_delivers`: `durable-queue`, `record-log`,
`idempotency-store` and `schedule-policy` depend (outside dev-dependencies,
transitively) on no crate of another layer, and their identifiers and strings
name none of `effect`, `began`, `doubt`, `confirm`, `capability`, `site`,
`store`, `shop`, `item`, `price`, `label`, `printer`, `tag`, `raster`, `page`.
Storage and ordering vocabulary that predates the rule (`RecordStore`,
`ItemId` and the like) is allowed by exact name, listed in the test. A fixture
that must fail proves the check.

## `effect-ledger`: what moved

The guard's durable half (PRN32 section 2 I-1) moved to its own crate, keyed by
**(message, attempt)** instead of a queue item. Its spec is
[DQ05](DQ05-effect-ledger.md). It keeps DQ-Q1 to Q6 and Q9 to Q12; Q4, Q11 and
Q12 are about effects and are its alone.

## Fake, build facts, deferred

`record-log`'s `FaultyMedium` and `FaultyRecordStore`, clocks moved by hand.
`no_std + alloc`, `#![forbid(unsafe_code)]`, `required_capabilities.json`
`[]`. Not here: handoff between queues and returning an `Owned` delivery (G3,
Phase 4e), a browser journal (G4, Phase 9), reply topics (G7, 4b), the
importer for an earlier journal (G9, Phase 5), the guard's loop and policy (G10, 4b).
PRN09's `print-queue` is not built on this path.
