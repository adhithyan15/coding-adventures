## Unreleased — a Brainfuck program that uses no cell allocates no tape (#22978)

### Changed

- The Brainfuck lowering prepends the `alloc_bytes` tape only when `main` loads
  or stores a cell. JIT dead-code elimination now keeps every `alloc_bytes`, so
  the unused tape would have kept an empty program on the interpreter tier.
