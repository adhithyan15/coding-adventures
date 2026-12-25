## Unreleased — `alloc_array` refuses a count it cannot size (#22993)

- `alloc_array` / `alloc_ref_array` computed `count * 8 + 8` unchecked, so
  `count = 2^61` allocated 8 bytes and recorded 2^61 elements. A negative count now
  traps `Trap.Bounds`; a count whose size does not fit an i64, or a null result
  from the allocator, calls `__twig_heap_limit_exceeded`.
- New test `alloc_array_bounds_simulator` executes the emitted code on any host.
