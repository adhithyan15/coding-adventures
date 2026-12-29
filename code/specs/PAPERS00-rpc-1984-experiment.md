# PAPERS00: Birrell–Nelson RPC retry experiment and evidence contract

This spec defines a deterministic in-process comparison inspired by Andrew D.
Birrell and Bruce Jay Nelson's 1984 paper *Implementing Remote Procedure
Calls*. The experiment is about retry and retained-result semantics. It is not
a production RPC implementation, a distributed-system proof, or a measurement
reported by the paper.

## Source and rights boundary

Bibliographic identity is citation metadata only: Birrell and Nelson, “Implementing
Remote Procedure Calls,” *ACM Transactions on Computer Systems* 2(1), February
1984, pp. 39–59, DOI `10.1145/2080.357392`. Crossref and two university-course
copies were reported as matching in #24096. ACM's notice at the start of the
article conditions copying and reserves republication. Store no PDF, OCR,
excerpt, transcript, claim byte pin, or transformed source. Printed pages and
PDF leaves are locators in this note, not byte anchors. Experiment evidence is
original UTF-8 output from this repository's synthetic model and must remain
separate from the citation record.

The note may describe Birrell and Nelson's stubs, binding, small-call cost,
conditional call guarantee, sequence-number history, result retransmission,
discard assumptions, and restart identities in original words. In particular,
a returned call indicates one invocation only under the paper's assumptions;
an exception can leave zero or one invocation indistinguishable to the caller.
The note must distinguish this historical mechanism from the modern bounded
cache below and from the experiment's atomic model transition.

## Synthetic model

A logical request has identity `(client incarnation, activity, sequence)` and
an immutable payload. A delivered request invokes a counter increment and
commits it before the server sends its reply. A sent request may be dropped;
a sent reply may be lost. The client retries the same identity and payload up
to three times. Handler invocations, committed effects, and the client's
returned-or-unknown outcome are counted separately. An identity control varies
client incarnation, activity, and sequence independently so each missing cache
key coordinate would cause a detectable false replay.

Compare two models from empty state:

* **Unprotected retry baseline:** every delivered request invokes the handler,
  commits one increment, and sends the resulting counter value.
* **Capacity-one retained-result cache:** on a miss, one counter increment and
  publication of `(identity, original payload, result)` are one model
  transition. A matching identity and payload replays the stored result with
  no handler invocation. A retained identity with a different payload is
  rejected without execution and without returning the old result. On
  capacity overflow the oldest entry is evicted.

The atomic commit/publication transition deliberately excludes a crash between
effect commit and cache write. The cache has no disk durability unless a test
explicitly models an atomic snapshot containing both counter and cache state.
One-entry retention is not a guarantee for retries after eviction. Identity
reuse after restart is not protected if the server counter survives but the
cache or client-incarnation history does not.

## Fixed retry schedules

The alphabet describes one transmission: `D` sends a request that is dropped;
`R` delivers the request, sends a reply, and loses that reply; `S` delivers the
request and its reply. Each fixture starts empty and has one fixed identity and
payload. The 15 cases are:

* Seven successful schedules: every `D`/`R` prefix of length zero, one, or two
  followed by one final `S`: `S`, `DS`, `RS`, `DDS`, `DRS`, `RDS`, `RRS`.
* All eight exhausted three-transmission schedules containing only `D` and
  `R`: `DDD`, `DDR`, `DRD`, `DRR`, `RDD`, `RDR`, `RRD`, `RRR`.

No unused suffix is executed. Each schedule reports attempts (including
dropped requests), server deliveries, handler invocations, committed
increments, replies sent, replies received, retained-result replay hits, peak
and final cache occupancy, client outcome, and returned value when present.
Attempt counts are not simulated time.

Independent expected results across the 15 equally weighted fixtures are 24
baseline increments and 14 cache increments, with seven returned client
results for each model. In `RS`, baseline commits two increments and returns 2;
the cache commits one increment and returns the original result 1. `DDD` and
`RRR` both end with an unknown client outcome: the former has zero server
effects, while the latter has one cached effect and two replay hits. A timeout
or exhausted attempt budget is never evidence of zero effects. A no-loss `S`
fixture has no duplicate-effect benefit but still pays one-entry storage.

## Retention, restart, and identity controls

Interpose activity B between A's committed request and A's lost-reply retry.
With capacity one, B evicts A; the retry misses and commits A again, making the
counter 3. With capacity two, A's original result is replayed after B, the
counter stays 2, and A receives result 1. The report records both policies'
entries and effects. This is a finite capacity comparison, not a traffic-rate
estimate.

Separately model restart with the counter persisted and cache lost: retrying A
repeats its effect under the same model identity. Restoring counter and cache
atomically replays A without another increment. Reusing an identity with a
different payload must reject without execution or an old-result reply.

Negative controls must reject a duplicate whose cached result is recomputed
from the current counter and must reject any report that labels `RRR` as zero
effects merely because its client result is unknown. Replay validity, server
effects, returned values, and correctness of broad claims are different
observations.

## Adj evidence boundary

The paper citation has a separate ID from all experiment IDs. Generate a
content-addressed UTF-8 report from the synthetic schedules and controls. The
Adj dictionary, rulebook, and query may pin only exact bytes of that generated
report. A scoped `RS` claim derives `2 - 1 = 1` avoided increment. A deliberately
overgeneralized claim that one cache entry prevents every duplicate effect may
replay from `RS` but must fail the independent capacity-one eviction oracle.
Shift one byte pin and require a localized provenance failure. No paper-source
span or historical answer is admitted as experiment evidence.

## Verification contract

Commit this contract before the bootstrap tests and model. The bounded runner
must enumerate the exact 15 schedules, emit all required counters, and write
the same report bytes in two independent runs. Tests cover schedule totals,
RS, DDD/RRR outcome separation, bounded retention, atomic and lost-cache
restart, payload collision, both semantic negative controls, canonical report
bytes, and Adj answer/provenance controls. Run the generated Adj freshness
check, the new Adj CLI E2E, the existing Turing 39-span E2E and renderer check,
and the Actor experiment regression. Keep changes out of production RPC
packages and live services.
