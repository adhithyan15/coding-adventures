---
category: Testing & coverage
---

# A justification ladder must keep trying the weaker forms after the strongest comparison finds a difference

In `hw-proof` `justify` (mutation adequacy, VER18 7.6) the first comparison, "the mutant and the original
agree on every state and input", returned a gap as soon as it found one difference. For small netlists
that comparison is exhaustive and finds differences in states the invariant excludes or the design never
reaches, so a mutant that the restricted forms (equal under the invariant, equal on a lockstep run) would
have justified was reported as a gap. The CPU netlists are too big to enumerate, so the bug never showed
there; a hand-built test on a two-flop design found it.

When a verification step is a ladder of justifications from strongest to weakest, a failed rung means
"try the next one", never "stop"; only a failure of the last rung is a verdict. Test the ladder on a design
small enough to take the exhaustive branch.
