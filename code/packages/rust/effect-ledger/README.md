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

It knows nothing of order or delivery, and nothing of what the effect is. The
code, its tests and its crash enumeration were moved here from `durable-queue`.
`no_std + alloc`, no capabilities.

## Usage

```rust
use effect_ledger::*;
use record_log::{Geometry, LogLimits, MemoryMedium};

struct NoClock;
impl TimeSource for NoClock {
    fn mono(&mut self) -> Ticks { Ticks(0) }
    fn wall(&mut self) -> Option<WallSecs> { None }
}

let geometry = Geometry { segments: 25, segment_bytes: 2048, erased: 0xFF, write_unit: 1 };
let limits = LogLimits { max_record: 1024, reserve_segments: 12 };
let config = LedgerConfig {
    max_entries: 8, max_meta: 16, max_checkpoint: 16, max_attempts: 3,
    retention: Retention { max_entries: 16, max_completed: 8, max_age: None, min_age: None }, history: 8,
};
let mut medium = MemoryMedium::new(geometry);
let (mut ledger, _) = Ledger::open(&mut medium, limits, config, Box::new(NoClock)).unwrap();
let message = Key::new(b"m1").unwrap();
// 1. Ask. 2. Record Began. 3. Act. 4. Record how it ended.
assert_eq!(ledger.delivered(&message), Ok(Delivered::Begin { attempt: 1 }));
let Ok(Begun::Token(token)) = ledger.begin(Begin {
    message: message.clone(),
    fingerprint: Fingerprint([0; 32]),
    scope: Scope::new(b"t").unwrap(),
    on_in_doubt: OnInDoubt::Block,
    policy_rev: 1,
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
- Get a token from `begin` **before** touching the outside world.
- A log error means **unknown**: drop the ledger, reopen and read what is true.
- An ended message is remembered only as long as `Retention` says. Keep it
  longer than the queue can redeliver.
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

Sampled with a seeded reference model and faults; `tests/fault_matrix.rs`
injects every medium effect at every call of a script using every operation;
`tests/store_faults.rs` does the same at the log's seam; `tests/exhaustive.rs`
is the whole transition table. Not a formal proof.

## Weaknesses

As `durable-queue`'s matrix: no `unsafe`, no capabilities, strict fuzzed
decoder, every store error poisons. Gaps: records are checksummed, not
authenticated; one writer per medium is assumed.
