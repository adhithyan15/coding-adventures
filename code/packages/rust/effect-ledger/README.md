# effect-ledger

The durable record of an effect that cannot be undone. Spec:
[`DQ05-effect-ledger.md`](../../../specs/DQ05-effect-ledger.md); PRN32 section 2
I-1 says why.

**At most once, with confirmation, or in doubt.** An attempt is never begun
while an earlier one's outcome is unknown, and `Done` needs a confirmation. It
is not "exactly once": when nobody knows, it says `InDoubt` and waits for a
person or policy.

## Where it sits

```text
 durable-queue ──delivery (at least once)──▶ guard ──▶ backend
                                               │
                                        effect-ledger ──▶ record-log ──▶ LogMedium (injected)
                                               └──▶ idempotency-store (message and event keys)
```

It knows nothing of order or delivery, and nothing of what the effect is.
`no_std + alloc`, no capabilities.

## Usage

```rust
use effect_ledger::*;
use record_log::{Geometry, LogLimits, MemoryMedium};

struct NoClock;
/// A stand-in: real code draws from the operating system's random source.
struct Counter(u64);
impl NonceSource for Counter {
    fn nonce(&mut self) -> Option<u64> { self.0 += 1; Some(self.0) }
}
impl TimeSource for NoClock {
    fn mono(&mut self) -> Ticks { Ticks(0) }
    fn wall(&mut self) -> Option<WallSecs> { None }
}

let geometry = Geometry { segments: 25, segment_bytes: 2048, erased: 0xFF, write_unit: 1 };
let limits = LogLimits { max_record: 1024, reserve_segments: 12 };
let config = LedgerConfig {
    max_entries: 8, max_meta: 16, max_checkpoint: 16, max_attempts: 3,
    max_keys: 16, retention_secs: 200, max_message_age_secs: 100, history: 8,
};
let mut medium = MemoryMedium::new(geometry);
let (mut ledger, _) = Ledger::open(&mut medium, limits, config, Box::new(NoClock), &mut Counter(0)).unwrap();
let message = Key::new(b"m1").unwrap();
// 1. Ask. 2. Record Began. 3. Act. 4. Record how it ended.
assert_eq!(ledger.delivered(&message), Ok(Delivered::Begin { attempt: 1 }));
let Ok(Begun::Token(token)) = ledger.begin(Begin {
    message: message.clone(),
    fingerprint: Fingerprint([0; 32]),
    scope: Scope::new(b"t").unwrap(),
    on_in_doubt: OnInDoubt::Block,
    policy_rev: 1,
    published: None,
    within_secs: Some(30),
    confirm_within: None,
    meta: b"",
}) else {
    panic!("nothing is in the way");
};
let seen = Confirmation { kind: ConfirmKind::Device, evidence: Outcome::empty() };
ledger.ended(&token, Ended::Confirmed(seen)).unwrap();
// Delivered again (the acknowledgement was lost): acknowledge and drop.
assert_eq!(ledger.delivered(&message), Ok(Delivered::Ended(EntryState::Done)));
```

## Using it correctly

- Call `delivered` for every delivery and obey it.
- Give `Begin` the message's `published` time: when it was first published, the
  same on every delivery. `TooOld` means the message may have been done and
  forgotten: a person decides.
- A key is forgotten only when a redelivery would be refused `TooOld`: the
  refusal compares publication times with a mark that only forgetting raises,
  so no clock (behind, ahead, jumping, absent) revives a message.
- `Held` means records may have been lost, or the mark was reset. Check the
  output, then `clear_torn_hold`, `clear_salvage_hold` or
  `clear_mark_reset_hold`. Never from a retry loop.
- If a clock that stayed far ahead has left every new message `TooOld`, a person
  (never code) may call `reset_forgotten_mark`, which holds everything first.
- A clock that is **behind** by more than `retention_secs - max_message_age_secs`
  answers `TooOld` to fresh messages: they look published in the future.
- Give `open` a `NonceSource` backed by the operating system's random source,
  never a counter or a seeded generator: it names the run in every token.
- Get a token from `begin` **before** touching the outside world.
- A log error means **unknown**: drop the ledger, reopen and read what is true.
- An ended message is remembered for `retention_secs`, which must exceed
  `max_message_age_secs`, the queue's redelivery window. Size `max_keys` for
  the peak: nothing is evicted to make room.
- Size `reserve_segments` for the worst snapshot **plus one**: the spare segment
  is what a salvage spends, so that a full ledger still compacts after it.
- One writer per medium.
- Every live entry can be ended: `resolve` with `Confirm` or `Abandon` takes an
  awaiting, in-doubt or re-armed entry (a `Began` one first lapses into doubt).
- `NotStarted` counts toward `max_attempts` like a retryable failure.

## Properties

| ID | Property | Mutant |
|---|---|---|
| DQ-Q1 | an acknowledged `begin` is never lost | medium ignores sync |
| DQ-Q2 | at most one entry per message | key in a second record |
| DQ-Q3 | recovery is the state before or after the call | two records for a transition |
| DQ-Q4 | a begun attempt is not begun again without being re-armed | `Began` recovers as re-armed |
| DQ-Q5 | terminal states never regress | stale token accepted |
| DQ-Q6 | damage is detected, never applied | silent salvage |
| DQ-Q9 | nothing begins in a scope blocked by doubt | snapshot forgets the block |
| DQ-Q10 | compaction preserves everything | snapshot drops checkpoints |
| DQ-Q11 | `Done` only with a confirmation | `Sent` recorded as `Done` |
| DQ-Q12 | an event key applies once | key in a second record |
| DQ-Q17 | from any reachable state a decision ends the entry | a re-armed entry takes none |
| DQ-Q18 | a backend that never starts reaches `Dead` | `NotStarted` never counts |
| DQ-Q19 | what the queue can still deliver is remembered | short retention accepted |
| DQ-Q20 | a hold lasts until a person clears it | hold kept only in memory |
| DQ-Q21 | losing the last record never runs an attempt again | no commit record |
| DQ-Q22 | a stepped-back clock never revives a message | forgetting leaves no mark |
| DQ-Q23 | nothing is forgotten by count | evicts by count |
| DQ-Q24 | no clock sequence gives a message two tokens | completion before publication; no mark |

## Faults

| Fault | Handling | Recovery | Test |
|---|---|---|---|
| crash before or after a medium call, torn append, lost tail, sync error, full, read error | typed error; poisoned | reopen shows the state before or after; a begun attempt is in doubt | `fault_matrix.rs` |
| every `LogError` and lost reply at the store seam | same | reopen over a clean log | `store_faults.rs` |
| torn or salvaged log | durable hold | a person clears it; work goes on | `holds.rs` |
| salvage of a full log (one reserved segment spent) | the budget leaves it over | compaction and decisions still work | `salvaged_full.rs` |
| rot in the last record | the commit record is what is lost | the attempt stays in doubt | `commit_records.rs` |
| rot anywhere, including in a snapshot | refused, or held | salvage, then the hold | `fault_matrix.rs`, `salvaged_snapshot.rs` |
| process crash, then power cut; rot after recovery | as above | never performed twice | `never_twice.rs` |
| clock behind, ahead, jumping or missing | publication times against the forgotten mark; `TooOld` | messages published after the mark go on | `clocks.rs`, `retention.rs`, `review_fuzz.rs` |
| clock far ahead long enough to raise the mark | new messages `TooOld` | a person resets the mark, under a hold | `clocks.rs` |
| salvage, twice over, then a kept token | `StaleToken` | the new token works | `tokens.rs` |
| one rotted bit hides a segment, its sequence numbers are issued again | the token's nonce does not match: `StaleToken` | the new token works | `rot_run.rs` |
| no usable nonce | `NoNonce`, no run; a hold already taken stays | open again with a working source | `tokens.rs` |
| clock behind by more than `retention_secs - max_message_age_secs` | fresh messages answer `TooOld` | correct the clock | `retention.rs` |

With `effect-machine` (PRN32): `NotStarted` is `Ended::NotStarted`, `Cancelled`
is `Failed { retry: false }`, `Abandoned` and `InDoubt` are `Unknown`.

Sampled with a seeded reference model and faults; `tests/fault_matrix.rs`
injects every medium effect at every call of a script using every operation;
`tests/store_faults.rs` does the same at the log's seam; `tests/exhaustive.rs`
is the whole transition table; `tests/no_test_hooks.rs` checks that no build a
consumer can ask for has the defect switches. Not a formal proof.

## Weaknesses

No `unsafe`, no capabilities, a strict fuzzed decoder, and every store error
poisons. Gaps: records are checksummed, not authenticated; one writer per
medium is assumed; there is no proof (E5) of any property; a key whose entry a
partial salvage lost stays in doubt and holds its slot.
