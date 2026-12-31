# emu-host-tape

Host side of the VOS paper tape ([VOS-006b](https://github.com/adhithyan15/coding-adventures/issues/23437)):
`tape_pump` feeds the reader from a byte source and drains the punch to
a byte sink, both by value. The session loop and the `main` that wires
real streams arrive with VOS-007.

## Class

**C** (contract component, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total (errors
are values); no `unsafe`, no heap, no floats.
