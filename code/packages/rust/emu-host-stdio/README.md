# emu-host-stdio

Real-terminal adapters for the verified-OS console ([VOS-006a](https://github.com/adhithyan15/coding-adventures/issues/23436),
[EMU00](../../specs/EMU00-emulator-framework)): `FdSource`/`FdSink`
instantiate the host-console byte interfaces over real standard streams.

## Class

**H** (host/composer, VOS01 section 1.6): this crate owns OS authority by
design — reading stdin and writing stdout — so the component shape rules
do not bind it. The verified core (`emu-core`, `emu-dev-console`, the
`emu-host-console` pump) never touches these types; only the host binary
wires them in. The `stdio` capability is declared (needs signed approval).

## Contract

- Sources are infallible by convention: EOF or a read error is `None`
  (end-of-input); the pump stops feeding either way.
- Sinks latch failure: a failed write/flush sets `failed()` permanently,
  later pushes are skipped, the pump keeps draining. The host checks the
  latch after the session.
- Every push flushes, so guest prompts are visible before the next
  blocking read.
- Generics keep it testable: instantiate over `Cursor`/`Vec`/failing
  writers instead of a real terminal.
