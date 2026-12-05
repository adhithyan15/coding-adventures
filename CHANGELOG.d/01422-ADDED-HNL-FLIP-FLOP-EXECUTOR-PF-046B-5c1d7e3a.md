### Added an executable flip-flop and HNL executor (PF-046b)

- `hardware-vm` gains `HnlSimulator`, the first code in the repo that runs a
  clocked cell: `DFF`, `DFF_R`, `DFF_S`, `DFF_RS` with rising-edge sampling,
  asynchronous reset/set and race-free sample-then-update, over flat HNL
  netlists. A 4-bit synchronous counter built from `DFF_R` and half adders
  counts 0..15, wraps and resets mid-count.
- `gate-netlist-format.md` and `hardware-vm.md` now pin down the sequential
  semantics and the HNL front end.
