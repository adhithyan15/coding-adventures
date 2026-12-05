---
category: Testing & coverage
---

# A COBS slot mutant must fail on the expected-byte assertion, not its sentinel bounds

The first COBS mutation changed the final code-slot write from `codeIndex` to
`codeIndex + 1`. The 253-zero boundary case then wrote at the one-past-end
sentinel, and `DataView.setUint8` raised `RangeError`. The harness expected the
named exact-byte assertion, so it correctly rejected this as a semantic
negative control even though the test failed.

Mutate an earlier reserved code slot instead. Its shifted write stays in
bounds, so the independent expected-byte comparison is the failure witness.
For source mutations, inspect the actual observed test failure before accepting
it; a bounded exception or generic nonzero exit is not proof that the intended
behavioral oracle caught the fault.
