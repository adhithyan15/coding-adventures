## 0.1.0: close the ambiguity check's charging gaps

- The VM run that confirms a witness gets the remaining byte budget as its
  workspace limit (it was unlimited); running out is "not analysed".
- Comparing two readers' saved slots is charged by the shorter length when
  they are not the same allocation.
- Closure vectors, the witness, replay paths and the closure scratch are
  charged before they are allocated; the replay charges a class scan per
  range; the character-intersection step no longer allocates.
- Growing tables are charged three times their size (old and new are both
  live while they grow). A new hostile test measures the checker's peak
  against a tight byte budget; it found growth of about 1.45 times the budget
  before this change.
