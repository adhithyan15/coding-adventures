---
category: Testing & coverage
---

# A suppressing staging context cannot prove that its transaction committed

### Failure

Independent review #23932 found that a valid provider context can suppress a
write, receipt-validation or cancellation exception. Code after `with` must not
unconditionally reactivate a journal or return a publication receipt.

### Correction

Set an explicit success witness only after exact commit receipt validation
inside the context. Check it after exit before permitting another effect. Owned
provider controls suppress write failure, lost commit response, bad receipt and
cancellation and verify the attempt remains blocked with no next provider call.
A successful context exit is resource-lifetime evidence, not commit evidence.
