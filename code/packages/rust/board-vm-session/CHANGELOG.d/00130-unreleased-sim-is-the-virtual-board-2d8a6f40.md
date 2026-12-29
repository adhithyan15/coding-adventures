### Changed

- `sim://` is `board-vm-virtual` (BVM26 F2c), not the loopback board:
  `sim://`, `sim://<profile>` or `sim://<scenario text>`, and the connection
  field says whether the profile mirrors a firmware. The default profile is
  `esp32`.
- A background run is answered `running` and carried on to its budget. A
  module over 248 bytes is refused, as on a board.
- Events carry pin numbers, so `gpio_close:?` no longer appears.

### Fixed

- The foreground test used a straight-line program, which finishes in one
  background slice since a slice became one lap; it now loops.
