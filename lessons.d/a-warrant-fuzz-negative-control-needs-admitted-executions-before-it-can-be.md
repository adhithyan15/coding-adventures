---
category: Testing & coverage
---

# A Warrant fuzz negative control needs admitted executions before it can be caught

The generated fuzz runner records a registered `corpus-mismatch` failure when
its campaign admits no inputs. The internal negative-control aggregator used to
count that failure as catching the injected adapter fault, even though the
claim body never ran. A configured iteration limit, nonempty seed corpus, or
nonzero fuzzer iteration count does not show that any input passed the claim's
admission predicate.

Retain the actual admitted count from the campaign in the private fuzz
negative-control result. A zero-admission member cannot add a name to
`caught_by`; let the existing eligible-member order continue. Keep the ordinary
suite failure and counters unchanged. This is only a lower bound: an admitted
panic can still be mistaken for a semantic fault detection, so final evidence
also needs typed source-origin classification at the actual evaluation site.
