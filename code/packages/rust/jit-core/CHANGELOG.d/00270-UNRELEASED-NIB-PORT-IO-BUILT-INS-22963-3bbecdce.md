## Unreleased - Nib port I/O built-ins (#22963)

- `CIRInstr::is_pure` treats `io_in` as an effect, so dead-code elimination keeps a port read whose value is unused.

