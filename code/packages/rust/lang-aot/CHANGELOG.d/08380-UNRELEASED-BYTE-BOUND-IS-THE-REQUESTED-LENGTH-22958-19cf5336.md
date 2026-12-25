## Unreleased — byte bound is the requested length (#22958)

- `byte_tape_bounds` adds a 17-byte buffer: index 16 is legal and 17 traps,
  although the allocator's block is larger.
