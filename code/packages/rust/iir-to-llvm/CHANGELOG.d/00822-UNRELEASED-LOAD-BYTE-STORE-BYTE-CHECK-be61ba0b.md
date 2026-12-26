## Unreleased — `load_byte` / `store_byte` check their bounds (#22958)

### Security

- `load_byte` and `store_byte` lowered to a bare `getelementptr` and access. Both now branch to `Trap.Bounds` for a null buffer or an index outside `0 <= idx < len`, where `len` is the size gc-core records before the block. Adds a dependency on `gc-core` for that offset.

