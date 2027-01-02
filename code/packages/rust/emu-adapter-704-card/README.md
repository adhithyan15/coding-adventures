# emu-adapter-704-card

IBM 704 card orders over `emu-dev-card` ([VOS-008](https://github.com/adhithyan15/coding-adventures/issues/23439),
[EMU00 section 4.7.1](../../specs/EMU00-emulator-framework)): `READ_COLS`
pulls column triples through the card pair and stores words into
simulator memory. The write half (`WRITE_COLS`) is a later slice.

## Class

**H** (host orchestrator): it drives the simulator's word accessors and
threads by-value device state. State is fixed capacity (const sizes,
closed enums); every operation is total except caller address bugs,
which error before anything moves. Run `cargo run -q -p vos-shape-check -- code/packages/rust/emu-adapter-704-card`
and the capability analyzer before pushing.
