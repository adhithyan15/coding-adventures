## Unreleased - Nib port I/O built-ins (#22963)

- NIB00 N18: `--emit=intel4004` compiles `port_read`, `port_write` and `ram_port_write`. For a port program only `main` is emitted, at ROM address 0, and it halts in place. The code generator is still straight-line only (no loops, branches or calls, #21446).
- Every other target refuses a port program with `target.<name>.no-ports` (`LangAotError::PortsUnsupported`); new public `check_ports_for` and `PortsUnsupported`.
- Tests: `tests/nib_ports.rs`, Nib source to 4004 image to simulator, compared with the reference interpreter's port log.
