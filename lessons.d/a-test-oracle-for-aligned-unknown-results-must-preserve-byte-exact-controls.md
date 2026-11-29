---
category: CI & GitHub Actions
---

# A test oracle for aligned unknown results must preserve byte-exact controls

The production strace parser recognizes an unknown result with one or more
ASCII spaces before `= ?`, because strace column-aligns the result. A test-only
regex for a refused bare `openat` result that required exactly one space could
miss that layout. Its PID-generation check also has to recognize aligned spawn
results, or a reused PID could evade the ambiguity guard.

Keep the exception narrow: anchor the full resumed `openat` line, allow only
ASCII spaces between `)` and `=`, and keep all arguments and the result exact.
Continue to require a same-generation terminal exit. Test tabs, argument tails,
trailing text, missing exits, and both complete and resumed padded spawn
records as negative controls; run the synthetic padded trace through the real
readers and assert that they still refuse it. This checks the oracle without
weakening production policy.

The historical CI artifact did not include the raw trace line. Its 43-byte
line summary pointed toward alignment, but did not prove the exact bytes.
State that uncertainty explicitly; validate the hypothesized padding with a
synthetic trace rather than describing it as the confirmed historical cause.

