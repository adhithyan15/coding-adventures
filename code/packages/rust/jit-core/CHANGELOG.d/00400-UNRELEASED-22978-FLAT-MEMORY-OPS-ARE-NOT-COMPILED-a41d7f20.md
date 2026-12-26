## Unreleased — `load_mem` / `store_mem` are no longer compiled (#22978)

### Fixed

- `GenericCirJit` never compiles `load_mem` / `store_mem`, whatever
  `with_linear_memory` is given: a function that uses them stays interpreted.
  Its tape was private to one call and kept only the low 8 bits, so
  `store_mem 0, 300; load_mem 0` read 44 compiled and 300 interpreted, and a
  store was invisible to the next function.
