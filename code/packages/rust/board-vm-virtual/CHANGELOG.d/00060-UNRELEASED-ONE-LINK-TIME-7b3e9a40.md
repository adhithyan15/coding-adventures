### Added

- `SLICES_PER_EXCHANGE`, the turns of a board's loop that pass while a
  request crosses a link, and `VirtualBoard::main_loop`, which runs them.
  Every stand-in for a link to a virtual board uses both (#24258).
