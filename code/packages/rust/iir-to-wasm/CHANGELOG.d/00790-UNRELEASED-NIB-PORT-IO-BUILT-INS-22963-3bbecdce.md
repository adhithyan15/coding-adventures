## Unreleased - Nib port I/O built-ins (#22963)

- The validator refuses a port operation (`io_in`, or a two-operand `io_out`) with `target.wasm.no-ports`. The one-operand print form of `io_out` is unaffected (#22959).

