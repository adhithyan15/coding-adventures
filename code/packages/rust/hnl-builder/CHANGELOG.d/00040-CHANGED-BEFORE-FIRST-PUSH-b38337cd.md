### Changed (before first push)

- `Limits::DEFAULT` takes `max_width`, `max_cells` and `max_nets` from the
  `gate-netlist-format` constants `MAX_WIDTH` (4,096), `MAX_FLAT_CELLS`
  (100,000) and `MAX_FLAT_BITS` (1,000,000). Anything the builder accepts by
  default can then be validated and flattened by the format.
- A test pins that the hardened format reader refuses a zero-width port.

