# emu-dev-console

Console device of the verified-OS program ([VOS-006a](https://github.com/adhithyan15/coding-adventures/issues/23436),
[EMU00](../../specs/EMU00-emulator-framework.md)): a byte UART data port as an
`emu-core` device. Guest stores append to a fixed output FIFO the board
drains; guest loads pop from a fixed input FIFO the host feeds. Full output
refuses (backpressure), empty input refuses (poll by refusal), non-zero
offsets refuse. Only the byte width is declared.

## Class

**C** (contract component, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total (errors
are values); no `unsafe`, no heap, no floats, shifts by literal amounts only.
