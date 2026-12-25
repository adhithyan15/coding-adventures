## Unreleased — `alloc_array` refuses a count it cannot size (#22993)

- The `count * elem_size + 8` of `alloc_array` wrapped. A negative count now traps
  `Trap.Bounds`; a count whose size does not fit an i64, or a null result from the
  allocator, calls `__twig_heap_limit_exceeded`.
