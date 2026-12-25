## Unreleased — `__twig_heap_limit_exceeded` (#22993)

- New runtime symbol: flush stdout, write `ending: HeapLimitExceeded` to stderr
  (LANG107 E7a), abort.
  It is LANG83 A2's out-of-memory ending, which is not a trap. The native and LLVM
  `alloc_array` lowerings call it.
