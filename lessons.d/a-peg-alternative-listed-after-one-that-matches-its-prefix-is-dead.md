---
category: Compiler / VM / language pipeline
---

# A PEG alternative listed after one that matches its prefix is dead, so test that every alternative of an ordered choice is reachable

**What happened.** ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8 wrote
`assignment_expression = conditional_expression | ... | left_hand_side_expression assignment_operator assignment_expression`.
The parsers are ordered-choice packrat PEGs: an alternation commits to the
first alternative that succeeds and never revisits it when a later token
fails. The conditional matches the `x` of `x = 5;`, so the statement failed
at `=`, and no assignment parsed under those versions (#22207). The same
conditional matched `(a)` of `(a) => a` and `x` of `x as T`, so arrows, `as`
and `satisfies` were dead in ts3.0-ts5.8, ts4.0 included, although ts4.0 had
the assignment form first. It went unnoticed because every port's tests used
`let x = 1;`-style declarations, and the TypeScript port parsed through a
different (generic) grammar.

**Do this.**
- In an ordered choice, list an alternative before any alternative that can
  match a prefix of it. A precedence-chain rule like `conditional_expression`
  goes last.
- For each alternative, add a test whose input can only be parsed through
  it, and assert the node it builds, not just "parses".
- Pair it with a negative control: rebuild the grammar with the old order
  in the test and check that the input fails. That proves the test sees the
  order.
- When the change is a reorder, parse a corpus with the old and the new
  grammar and require identical trees for every source the old one parsed.
