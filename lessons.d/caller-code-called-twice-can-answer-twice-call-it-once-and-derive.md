---
category: Testing & coverage
---

# Caller code called twice can answer twice: call it once and derive the other instances structurally

In `hw-proof` slice 2 the third review found two HIGH findings with one root. A 1-induction step
obligation needs the predicate `P` at the state `s` (assumed) and at the next state `d(s,i)` (to be
proved); a `bmc(N)` obligation needs `Env` at every clock. The engine got each instance by **calling
the claim's closure again**, and it digested and checked only the first call. A predicate with a
`Cell` counter was honest on the call that was assumed and digested and weaker on the call that was
proved; an `Env` was the stated one at clock 0 and a stronger one later. The receipt named a predicate
that was not the one proved.

The second finding was the same shape in the API: a builder (`with_predicate`) that was meant for
invariant claims was accepted on a step claim, where the same field means "assumed, and must be
cited". The assumption was real and the row did not mention it.

What to do instead:

- **Call caller-supplied code exactly once per build** and derive every other instance from the
  result by structural substitution (here: copy the AIG cone through a node map with the variables
  replaced). Then "the instance that was checked" and "the instance that was used" are the same
  object by construction, and the number of calls does not depend on the depth. Comparing digests
  of two calls is the weaker fix: it catches a difference only where someone thought to compare.
- When several builds of one claim must agree (a proof, its controls, its witnesses), compare
  **every** piece of caller code across them. The specification was the piece left out: the
  predicates were compared, the spec was not.
- Test with **stateful** hostile code, not only wrong code: a predicate periodic in its call count,
  over every period and phase, and a fuzz mode that does the same on random designs. A pure wrong
  predicate never finds this class.
- If a field means two things depending on the kind of the object ("the conjuncts of an invariant"
  and "the cited assumption of a step claim"), give the builders that write it **different types**
  so the wrong combination does not compile, and still refuse the combination at run time and in
  the output grammar (here: an `inv=` digest in a row exactly when the row is about a predicate set
  or cites one).
- A control that cannot fail is documentation, not evidence. Before counting a check as evidence,
  ask whether the thing it checks follows by logic from checks that already passed.

