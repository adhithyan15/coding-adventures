---
category: Testing & coverage
---

# a change to where the budget stops must update every adapter that predicts the stop

### What went wrong

e13467985b made `board-vm-runtime` compare its instruction budget only at check
points. The same series updated `board-vm-loopback` and the Uno R4 crate, and
missed `board-vm-browser`, which checked its own reports against "executed ==
budget" and so rejected every run: 15 tests failed, and stayed failing on every
branch above that commit.

### What to do

- A change to where a run stops is a change to a contract. Before committing,
  list its dependents (`cargo tree -i board-vm-runtime`) and run all of their
  tests, not only those of the crates you edited.
- An adapter that predicts the stop should compute it in one named function
  with the rule beside it, and its tests should find it independently.
