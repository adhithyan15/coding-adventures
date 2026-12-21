# Changelog: `hnl-flat-check`

## 0.1.0

- New crate (assurance slice A4, #22227, epic #22223): the per-netlist output check of the HNL
  flattener, for the open assumption `tcb.hnl.from-netlist-correct`.
- `elaborate`: an independent walk of the hierarchical source that builds a wire arena and a list of
  primitive leaves, with their flat instance names (path joined with `_`, clash suffixes) and net
  names. Calls neither `Netlist::flatten` nor `from_netlist`; refuses a source with no flattening
  (`SourceDefect`).
- `number`: the ids the flat file must use (constants, inputs, flip-flops by flat name, cells by a
  Kahn walk, smallest name first, in an ordered set).
- `check`, `check_bytes`: compare a flat netlist with the source, in the order name, ports, cell
  counts by kind, flip-flop pins, cell pins, output bits, symbols; `Refusal` names the part and both
  sides. `CellMissing`/`CellExtra`/`FlopMissing`/`FlopExtra`, `KindAt`, `CrossedNet`, `SwappedPins`,
  `OutputBit`, `Ports`, `TopName`, `Symbol`, `SymbolCount`, `Source`, `Unreadable`.
- Tests: agreement with the converter on a reference design (two module levels, an unconnected child
  port, a name clash, all four flip-flop kinds, constants, a bus); one sabotage test per error class
  on the flat side and the source side; a sweep of every single-id edit of every pin; every
  `SourceDefect`; an independence scan of the sources. 98.7% line coverage.
- Rung: tested. Does not discharge `tcb.hnl.from-netlist-correct`.
- Workspace: added to `code/packages/rust/Cargo.toml` (and `Cargo.lock`). No third-party crate.
