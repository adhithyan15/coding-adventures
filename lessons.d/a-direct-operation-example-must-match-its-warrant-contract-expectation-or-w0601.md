---
category: Testing & coverage
---

# A direct-operation example must match its Warrant contract expectation or W0601 refuses before the native failure

### What went wrong

A B2 diagnostic fixture gave a direct operation example an expected tuple that contradicted the operation's own `ensures` clause. Warrant's W0601 self-consistency check rejected the document before the generated harness could call the deliberately faulty native implementation. That made the intended runtime-failure case untestable and could be mistaken for evidence that the observer caught the native defect.

### The fix

Keep the example expectation contract-consistent, then make the native subject return the bad value. For an unavailable closure case, use a valid expected state and let the subject produce the state whose closure is unevaluable. Use a claim when an antecedent-false witness is needed and a direct example would be rejected by self-consistency.

### What to do next time

For a runtime-fault fixture, first prove the Warrant document itself passes parsing, typing, and W0601 checks. Then assert the generated writer records the native failure or unevaluable observation. Keep generator-refusal tests separate from runtime-observer tests. This complements the legal-name and honest-witness fixture lesson: an honest contract example is required even when the native implementation is intentionally wrong.
