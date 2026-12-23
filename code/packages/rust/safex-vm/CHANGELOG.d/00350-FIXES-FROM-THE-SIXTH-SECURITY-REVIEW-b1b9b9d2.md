### Fixes from the sixth security review

- Two budget off-by-ones survived the tests. `find`'s result need and the
  total compile steps of keyword lists and `text up to` are now pinned
  exactly: the limit passes and one less is the typed error.
- SAFEX21 §12 lists more of the allocations that are bounded but infallible,
  and says which part of a call's memory uses `try_reserve`.
- `Limits`, `GenerationLimits` and SAFEX21 say that raising a size limit can
  turn a typed error into an allocation abort, with the measured size.
- `BUILD` runs the fuzz targets without the `trace` feature too, and the
  README says a plain debug test run is very slow.
