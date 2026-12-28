---
category: Security boundaries
---

# Reconcile an existing lifecycle contract before changing the same semantic profile

Independent D21f design review found that its draft reused D21c's
snapshot-sequential-reservation-v1 tag while reversing request/Busy precedence,
allowing a concurrent close to cancel reads, and failing to retain cleanup-error
semantics. D21c already specified those behaviors. Calling the new text an exact
contract did not reconcile the contradiction; it was a medium review finding.

Read the existing semantic profile, not only its interface and catalog limits,
before extending a binding contract. Preserve its established ordering and
cleanup results or explicitly specify/version a reviewed change before code.
The corrected v1 draft retains request validation before Busy, Busy on concurrent
close, one cleanup after logical close, and observable sticky Io on cleanup
failure. Logical invalidation must never be reported as successful cleanup.
