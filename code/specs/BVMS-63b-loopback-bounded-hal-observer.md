# BVMS-63b: Bounded loopback HAL observer

**Status:** Proposed normative contract; implementation and qualification are
not asserted by this shard.
**Issue:** #20933, bounded-observer prerequisite for the later simulator and
browser consumers.

This document restores the BVMS-63b contract as a spec-only postimage. It does
not allocate a new work item, claim current-main adoption, or replace the
archived candidate specification.

## Normative observer contract

`FakeHal` keeps its existing public type, constructor, event accessor, clear
method, mutable accessor, and `BoardHal` behavior. The real consumer-facing
observer API is also public and exact: `FakeHal::observer_overflowed()`,
`FakeHal::dropped_event_count()`, `FakeHal::reset_event_observer()`, and the
exported `FAKE_HAL_EVENT_CAPACITY` constant. The backing const-capacity
observer and the capacity-zero test helper remain private implementation/test
details. Every event currently emitted by GPIO open/write/read/close and sleep
is recorded immediately and in order. No capability, time-read,
unsupported-default, or new synthetic event is introduced.

When the observer is full, it drops the newest event, sets sticky overflow,
and saturating-increments a cumulative `u64` dropped counter. A close operation
attempt records its close event before returning its error, subject to the
same capacity rule as every other event. Overflow must
not change HAL return values, token allocation, time advancement, error
classification, runtime execution, or handle cleanup.

`clear_events()` removes only retained events. It preserves overflow evidence
and the cumulative dropped counter. The public `reset_event_observer()` method
empties retained events and resets both overflow fields. Direct HAL calls
through `fake_hal_mut()` use the same recorder. No mutable inner event store is
exposed.

The observer reserves bounded storage once and checks capacity before every
push. `FakeHal::Clone` explicitly clones only the retained prefix into equally
bounded storage; a later push on either instance must not grow beyond capacity
or share mutable observer state. A capacity-zero observer retains nothing,
marks overflow on every record, and saturates its dropped counter.

## Consumer boundary

The observer contract is independent of presentation consumers. Before source
promotion, the CLI 63d simulator consumer must be updated and qualified against
this observer: it must process the retained prefix, display at most 24 detail
lines, distinguish hidden retained events from known HAL loss and unknown loss,
and invalidate token mappings according to its accepted 63d contract. The
PF-047b browser consumer must likewise be updated and source-qualified against
the bounded observer and its explicit cleanup/quarantine contract.

The native browser adapter is a fixed onboard Blink demo only. It is not a
general arbitrary-program or arbitrary-`BoardHal` trace consumer, MCU
simulator, firmware test, or hardware-in-loop result.

## Required tests

Tests must use the existing public `FakeHal`/`LoopbackBoard` surfaces wherever
possible and must not add public hooks solely for coverage. They must verify:

- exact event order and the 128th retained event;
- newest-event dropping at 129, sticky overflow through `clear_events()`,
  explicit reset, and saturating counts including capacity zero;
- clone state/capacity independence and bounded reservations;
- close recording and unchanged HAL error/cleanup behavior;
- public mutable-accessor recording, clock effects, unsupported modes,
  malformed frames, and stable protocol errors;
- the existing long run/STOP loop still proves all operations and tokens while
  asserting bounded observer state;
- independent adversarial consumer controls remain separate from positive
  qualification: malformed event shapes, loss metadata, cleanup failures, and
  response-loss quarantine must not be counted as real Blink traces.

The independent finite Blink phase oracle remains the acceptance oracle for the
browser demo. It must not be replaced by FakeHal-derived expected values or by
generated artifacts.

## Promotion and evidence boundary

The spec must be committed before implementation. Source promotion requires a
fresh exact-head review of the loopback observer, the CLI 63d consumer, and the
PF-047b native/browser consumers, followed by their applicable tests and
source-qualified evidence. No coverage percentage, universal behavior claim,
CVE claim, generated-warrant result, WASM result, browser result, hardware
result, or current production coverage claim is made here.

### Historical appendix: issue #20933

Earlier isolated candidate runs and source/tree/blob identifiers belong to the
historical issue-20933 record. They are retained only as provenance for why
this bounded observer contract exists; they are not current-main evidence and
must not be copied into status fields or used as qualification claims for this
postimage.
