## Unreleased — link for native extensions

- `link`: the serial path as one call for hosts that build their own frames
  (the Ruby and Python SDKs): `WireLink::exchange` and `ping` over start-up
  synchronisation, console filter, exchange deadline and quiet close, with a
  request-id check and reopen-after-failure. `open_serial_port` moved here
  from `start`, which now uses it.
- `assembly::assemble_declaring` declares more stack than a program needs, so
  a host can reproduce a `board-vm-asm` module byte for byte.
