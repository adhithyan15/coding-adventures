# emu-host-card

Host side of the verified-OS punched card ([VOS-008](https://github.com/adhithyan15/coding-adventures/issues/23439),
[EMU00 section 4.7.1](../../specs/EMU00-emulator-framework)): a by-value
feed/drain pump that moves host byte-pairs into the card reader as
validated 12-bit columns and punched bytes out to the host sink. The
reader validates whole columns at feed time; the punch drain is
byte-transparent (reassembly and range validation live with the 704
adapter, a later slice).

## Class

**C** (contract component, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is
fixed capacity (const sizes, closed enums); every operation is total
(refusals are latched values, never panics). Run `cargo run -q -p vos-shape-check -- code/packages/rust/emu-host-card`
and the capability analyzer before pushing.
