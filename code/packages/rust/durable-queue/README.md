# durable-queue

Durable publish/subscribe, and nothing else. Spec:
[`DQ02-durable-queue.md`](../../../specs/DQ02-durable-queue.md) (revision 2).

Publishers put opaque payloads on opaque topics. Every subscription of a topic
is offered each message under a lease until it is acknowledged, dead-lettered
or withdrawn. A delivery left unanswered is **held** unless its topic opts in to **at-least-once** redelivery.
The queue never knows whether the work happened. For work that cannot be undone,
guard it with [`effect-ledger`](../effect-ledger): it gives **at most once with
confirmation**, or says the outcome is **in doubt** and waits for a decision.

## What it gives

- `publish` once per key and fingerprint; priority then publish order, or any
  `schedule-policy` order (`DueWindow` for deadlines).
- `subscribe`, `claim_next`, `renew`, `ack`, `release`, `unhold`, `complete`.
- `stuck`: a message the ordering policy could not re-rank (offered last).
  `claim_next` answers `NoneEligible { scan_limited }` when the policy's
  scan bound was reached.
- A fence on every lease that only rises; a late `ack` is `StaleClaim`.
- Latest wins by compact key, and one message per key out, or possibly out,
  at a time: a delivery held in doubt keeps its key busy until released.
- Expiry, maximum attempts with backoff, dead letters with `replay` and
  `discard`. Nothing is dropped silently.
- `cancel`, `reprioritize`, `transfer` for undelivered messages.
- Compaction, and an owner tag.

The crate documentation in `src/lib.rs` has a runnable example.

## Using it correctly

- A lease that ends without an answer is **held** (`HoldReason::Lapsed`) until
  you `unhold` it: the work may have been done. Set
  `TopicSettings::lapse` to `LapsePolicy::Redeliver` only for work that is
  safe to do twice; that topic is then at-least-once.
- A log error means **unknown**: drop the queue, reopen and read what is true.
  Views of a poisoned queue may be behind the log.
- After a torn tail or a salvage, every unsettled delivery is held
  (`HoldReason::Torn` or `Salvaged`, listed by `held()`). A person, or your
  own record of what you did, decides each one with `unhold` (or `discard`).
- Pass `open` a `NonceSource` backed by the operating system's random
  numbers. Every queue, and every loss, gets a new `incarnation`, and other
  ids and tokens answer `StaleIncarnation`: list the messages again.
- `losses()` keeps each loss until you call `acknowledge_losses()`. Keys of
  ended messages may be gone after a salvage, so a publisher's retry can
  arrive as a new message.
- A lease is over at its deadline, on the monotonic clock: `ack` then is
  `StaleClaim`, and the delivery is held or offered again as above.
- A power cut during the very first `open` of a new medium leaves a torn
  record: the next `open` lists a `Torn` loss on an empty queue, and
  `claim_owner` answers `LossUnacknowledged`. An application that claims at
  startup stops there until it has inspected `losses()` and called
  `acknowledge_losses()`; decide in advance when yours may do so.
- A dead letter held in doubt (`Lapsed`, `Torn` or `Salvaged`) keeps its
  compact key busy, so newer messages of that key wait until you `unhold` or
  `discard` it. Compaction keeps the hold.
- One writer per medium.
- `open` answers `NoRoom` and writes nothing when what the log holds no longer
  fits the reserve (a smaller geometry, or larger limits than it was written
  with). Keep `reserve_segments` one above the need if salvage must still be
  able to compact.

## Weaknesses

| Area | Holds | Does not |
|---|---|---|
| memory | `forbid(unsafe_code)`, strict decoder, fuzzed | |
| authority | no capabilities; medium and clocks injected | |
| integrity | every record checksummed | records are not authenticated |
| delivery | fenced; unanswered leases held, or at least once by opt-in; everything unsettled held after lost records | never "exactly once"; see `effect-ledger` |
| ownership | the owner tag stops a wrong program | it is not authentication |
| concurrency | | one writer per medium is assumed |

## Fault matrix

| Fault | Answer | After reopen | Test |
|---|---|---|---|
| power cut before or after any call, unsynced tail lost | log error, poisoned | state before or after the call | `tests/fault_matrix.rs` |
| torn append, sync error, medium full | log error, poisoned | the same; after a torn tail, all unsettled held | `tests/fault_matrix.rs`, `tests/recovery_holds.rs` |
| process crash, then power cut; rot after recovery | refusal, or held, or unchanged | nothing told is lost or repeated | `tests/crash_sweep.rs` |
| failure while a loss is being recorded | `open` fails, nothing appended | heard again | `tests/recovery_holds.rs` |
| second power cut during recovery | open fails | the same | `tests/fault_matrix.rs` |
| flipped bit, running or at rest | typed damage error, or only the very last record lost | a state it had, held if a record was lost, or refusal | `tests/fault_matrix.rs` |
| ordering policy panics while indexing | panic reaches the caller, queue poisoned | message offered | `tests/policy_faults.rs` |
| failed `payload` read | error, not poisoned | unchanged | `tests/store_faults.rs` |
| store refuses, loses a reply, fails to compact | error, poisoned | before or after | `tests/store_faults.rs` |
| fault while claiming the owner tag | error | tag wholly there or not | `tests/owner.rs` |
| consumer sleeps past its lease, `maintain` run or not | `StaleClaim`; held, or offered again on a `Redeliver` topic | the same | `src/lease_tests.rs` |
| fault while `claim_next` records a lapse | log error, poisoned | before or after; nothing lost | `src/lease_tests.rs` |
| two workers, leases lapsing, reopens | never two owners | nothing lost | `src/lease_tests.rs` |
| `max_attempts = 0` or an index too small | `BadConfig` | unchanged, nothing written | `src/lease_tests.rs` |

## Properties

DQ-Q1, Q2, Q3, Q5 to Q10 and Q13 to Q16, each with a mutant that must fail, in
`src/property_tests.rs` (the table is in the spec). A seeded reference model,
crash lives (`tests/model.rs`), fuzzing of the decoder, of media and of
operation scripts, the state and operation table (`tests/exhaustive.rs`) and
limits (`tests/hostile.rs`). Seeded lives of faults, crashes and rot (`tests/random_lives.rs`;
`FUZZ_LIVES`, `FUZZ_SEED`). `tests/no_test_hooks.rs` keeps the mutants out of
real builds. `tests/arch.rs` checks that the queue names no
effect, backend or domain. Sampled, not a formal proof.

Branch coverage (`cargo llvm-cov --branch`): 95.3% (322/338) counting each
source branch once across instantiations, 91.1% as `llvm-cov` totals them.
Most unreached source branches are defensive lookups that a checked record
makes infallible. No E5 proof.
