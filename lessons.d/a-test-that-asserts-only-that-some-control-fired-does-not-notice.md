---
category: Testing & coverage
---

# A test that asserts only that some control fired does not notice when a whole class of candidates is dropped

In VER04y slice 6b every row needed a sabotaged copy that made its obligation satisfiable, and the
tests asserted that a control fired. Deleting all thirteen backend mutants passed the whole suite,
because the graph-edit fallbacks fired instead. Pin WHICH candidate fired, by a stable id, for each
row of at least one claim, and give each candidate a fixed place in its list so the pin does not
move when an unrelated candidate is added. The same review found other checks with no failing test
(a digest, a claim-level field, the second conjunct of a list): for each check, delete it and see a
test fail before calling it tested.
