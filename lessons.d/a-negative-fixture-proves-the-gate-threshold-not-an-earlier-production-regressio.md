---
category: Testing & coverage
---

# A negative fixture proves the gate threshold, not an earlier production regression

The diagram work added a source-defined 12px caption fixture to prove that the
responsive probe enforces a 16px floor. I initially described that fixture as
evidence that the built Product page had regressed to 12px before its style
change. The preserved browser receipt was post-change, and removing the new
rule from the current built artifact still computed 16px, so the old production
state and its cause were not established.

Keep the claims separate: a negative fixture proves the gate rejects its
authored bad input; a production regression claim needs a retained pre-change
artifact bound to its source hash, with the measured computed style and
relevant cascade. If that baseline is unavailable, record the gap and describe
only the behavior that was reproduced.
