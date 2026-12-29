## Unreleased: sim is the virtual board

### Changed

- `sim://` is `board-vm-virtual` (BVM26 F2c), not the loopback board:
  `sim://`, `sim://<profile>` or `sim://<scenario text>`, and the connection
  field says whether the profile mirrors a firmware. The default profile is
  `esp32`.
- A background run is answered `running` after one slice, and goes on before
  each later request until it halts or is stopped. A module over 248 bytes is refused, as on a board.
- Events carry pin numbers, so `gpio_close:?` no longer appears.
