# Defer provisional iteration marks before building hash tables

- Lazily reserve one bounded, fully charged buffer for provisional state/offset
  pairs. A longer candidate discards the short prefix without hash-table work.
- Flush a full prefix in visit order and record the rest directly until the
  match extends; flush every retained mark before committing the search.
- Keep the empty-dead-store check inline and the recorded-state lookup separate.
- Fall back to direct recording for tight budgets or reservation failure.
  Retained buffer capacity remains charged throughout the iteration call.
- Cover mark-set equivalence, overflow, lazy allocation and shared workspace
  boundaries. Performance is measured separately, with no timing test gate.
