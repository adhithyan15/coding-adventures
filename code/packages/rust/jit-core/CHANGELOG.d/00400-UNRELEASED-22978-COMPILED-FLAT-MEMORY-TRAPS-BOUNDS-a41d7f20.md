## Unreleased — compiled `load_mem` / `store_mem` match the interpreter's bounds (#22978)

### Fixed

- `GenericCirJit` traps `Trap.Bounds` for a flat-memory read or write outside
  the memory. A read used to return `0` and a write raised a `Custom` error.
- `load_mem` / `store_mem` compile only when `with_linear_memory` is given
  vm-core's `FLAT_MEMORY_BYTES`. Any other size is refused, so the function
  stays interpreted rather than trapping on different addresses.
