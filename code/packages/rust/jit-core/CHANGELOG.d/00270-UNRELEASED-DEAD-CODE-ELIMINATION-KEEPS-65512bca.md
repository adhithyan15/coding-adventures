## Unreleased — dead-code elimination keeps `load_byte` (#22958)

### Fixed

- `CIRInstr::is_pure` no longer calls `load_byte` pure. It traps `Trap.Bounds` out of range, so a read whose value is unused must not be deleted.

