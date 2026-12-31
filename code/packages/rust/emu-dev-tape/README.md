# emu-dev-tape

Paper-tape reader and punch for the verified-OS EDSAC rung ([VOS-006b](https://github.com/adhithyan15/coding-adventures/issues/23437),
[EMU00 section 4.7](../../specs/EMU00-emulator-framework)): 5-hole frame
devices as `emu-core` bus devices. The reader streams host-fed frames to
the board oldest first with an explicit host seal for end-of-data; the
punch collects board-written frames for the host drain oldest first.

## Class

**C** (contract component, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total (errors
are values); no `unsafe`, no heap, no floats.
