### A panicking policy loses nothing

#### Fixed

- A policy that panicked during `update` removed the item from the index; one
  that panicked during a re-ranking left the item at its old rank for ever.
  Both now leave the index as it was, with the re-ranking still due.

#### Added

- `tests/fault_matrix.rs`: injected policy and filter panics.
- DQ03 and the README say that stacked `Escalate` chains add up to the limit.
