# emu-host-console

Host side of the verified-OS console ([VOS-006a](https://github.com/adhithyan15/coding-adventures/issues/23436),
[EMU00](../../specs/EMU00-emulator-framework)): byte interfaces plus a by-value
pump plus fixed-capacity fakes. The pump moves host input into the device and
device output to the host without touching a real terminal; real stdin/stdout
adapters implement the traits where the host binary lives.

## Class

**C** (contract component, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total (errors
are values); no `unsafe`, no heap, no floats.
