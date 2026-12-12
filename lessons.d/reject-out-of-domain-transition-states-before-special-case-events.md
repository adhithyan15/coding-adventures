---
category: Testing & coverage
---

# Reject out-of-domain transition states before special-case events

HWEB32's transition helper accepted EOF before checking that its state value
belonged to the declared finite state set. A Go enum is an integer type, so
callers and exhaustive probes can pass values beyond its named constants.
The EOF branch then treated an unknown value as a valid completed state.

Check that a state is in range before handling EOF or any other special event.
Keep exhaustive tests over all representable enum values so the helper's
finite relation rejects invalid states directly instead of relying only on
public-parser reachability.
