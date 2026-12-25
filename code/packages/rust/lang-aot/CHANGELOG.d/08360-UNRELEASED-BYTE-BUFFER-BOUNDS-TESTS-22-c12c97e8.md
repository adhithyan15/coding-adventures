## Unreleased — byte-buffer bounds tests (#22958)

### Added

- `tests/byte_tape_bounds.rs`: `load_byte` / `store_byte` outside the buffer, and a Brainfuck program leaving its tape, trap `Trap.Bounds` on the native and LLVM columns. Added to `BUILD`.

