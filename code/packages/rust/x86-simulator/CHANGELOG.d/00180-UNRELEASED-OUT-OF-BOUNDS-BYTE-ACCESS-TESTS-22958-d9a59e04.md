## Unreleased — out-of-bounds byte access tests (#22958)

- New test `byte_bounds`: `load_byte` / `store_byte` outside a 17-byte buffer
  reach `__twig_trap`, so the size word the simulated allocator records is
  exercised out of range.
