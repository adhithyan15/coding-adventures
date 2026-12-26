## 0.1.0: empty repetition rounds (spec change)

- **Spec change**, SAFEX20 §6.1: every round of a repetition is a step of the
  derivation; a round may match empty; results that differ only by the branch
  taken in an empty round are different results. The VM and the ambiguity
  check already read it this way.
- The test oracle now lists empty rounds (all of them up to a maximum; one
  spare empty round per position without one), so it confirms the refusal of
  `($ | $ | "\r"){0,2} "aa"`.
- The differential fuzz target no longer skips that shape.
