# emu-dev-card

Punched-card reader for the verified-OS IBM 704 rung ([VOS-008](https://github.com/adhithyan15/coding-adventures/issues/23439),
[EMU00 section 4.7](../../specs/EMU00-emulator-framework)): an 80-column card
device as an `emu-core` bus device. The reader streams host-fed 12-bit
columns to the board oldest first (low byte first across two unit
accesses) with an explicit host seal for end-of-data.

## Class

**C** (contract component, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total (errors
are refusal-code values, never panics); `columns_waiting` shifts instead of
dividing. Run `cargo run -q -p vos-shape-check -- code/packages/rust/emu-dev-card`
and the capability analyzer before pushing.
