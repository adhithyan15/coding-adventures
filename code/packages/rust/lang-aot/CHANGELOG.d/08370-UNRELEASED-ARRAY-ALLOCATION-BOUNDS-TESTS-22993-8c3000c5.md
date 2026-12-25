## Unreleased — array allocation bounds tests (#22993)

- New test `array_alloc_bounds` (listed in `BUILD`): negative, wrapping and
  unallocatable counts must fail on the native and LLVM columns.
