---
category: Security boundaries
---

# A sandbox capability skip can hide native cancellation protocol bugs

Namespace and mount integration tests correctly skip on hosts that cannot run
the sandbox, but that skip also skips every protocol branch exercised only by
the integration test. Keep deterministic no-namespace tests for parent and
supervisor control frames, cancellation before readiness, authorization only
after init is parked, cancel-versus-success, malformed or missing
acknowledgements, and pidfd kill plus exact `Wait4`. Retain capability-gated
normal and cancellation integration tests as a separate proof that the actual
Linux sandbox path works in the required CI lane.
