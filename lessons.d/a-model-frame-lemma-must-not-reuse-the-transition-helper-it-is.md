---
category: Testing & coverage
---

# A model frame lemma must not reuse the transition helper it is checking

The pool frame lemma compared `put(...)` with a record built using the same
`set_at(...)` helper. Replacing `set_at` with a function that overwrote every
bit changed both sides identically, so the lemma survived with zero failures.
State the expected value independently for each field, such as
`if id == 0u8 then value else b0`, and mutate the shared helper itself to
confirm the frame lemma kills that defect. A mutant of the transition helper
alone does not test a defect shared by the transition and its oracle.
