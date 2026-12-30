## Unreleased (G1-10, #21673: non-interference P5, budget P7, pins P6d)

- **P5**: four two-copy miters `gate/ingotg1/top/lane{i}-noninterference` over the flat chip
  (`noninterference::miter`): lane i's state and all shared state equal, the other three lanes
  free, lane i's 45 flops and the 43 non-display shared flops compared. All four UNSAT on the real
  chip (collapsed miters: the copies hash to the same net; documented in the README). The spec
  (GPU00 P5, 7.3) now says which flops are compared.
- **P5s**: `noninterference::check_structure` (kind `structural`): lane reads, closure of the shared
  side, display shape, readers of lane flops. The display select is also a function claim,
  `top/display-b{0..5}` (miter + 64-case enumeration), because a reversed select has the graph
  of the right one.
- **P7**: `top/budget` (miter + 1024-case enumeration) on a cut of the real chip, B1 and B2 in the
  structure record.
- **P6d**: `timing_spec::run`, 841,600 clocks, every pin every clock, closed-form colours,
  `hold` low in frame 0 and high from frame 1. Rung `tested`.
- `receipts/structure.txt` and `gen-structure` / `check-structure` for the claims that are not engine
  rows; `receipts/top.txt` gains 18 rows (existing rows unchanged), `evidence/hw-claims.json` has
  39 claim rows (was 21).
- New sabotage carriers: `sabotage::TopPlan` (brick, display select, hold pin, hs polarity),
  `NiFault`, `WiringFault::WriteEnableFromPreviousLaneMoff`, and `flatedit` (edits of a flat netlist).
- Review findings: a display select on `h[1:0]` is a P5s (c) violation and refused by the display cut,
  on `{h[2], h[3]}` rejected by the display rows and P6d; the `hold` pin read from the wrong `uio_in`
  bit is rejected by P6d at the third frame.

