# Changelog: `hnl-flat-check`

## 0.1.0, round 2 (review fixes for A4)

- Port lists are compared as `(name, width)` lists, never as formatted text; lengths are compared
  before any pairing and output bits are read with `get`. A source name outside the HNLF grammar
  (top, port, flip-flop symbol) is `SourceDefect::BadName`. Three regression tests.
- `elab` is rebuilt so that it shares no structure with `flatten`: instance tree first, names from
  paths against a set, wires resolved upward on demand. New `tests/random.rs`: 400 seeded random
  hierarchies against `Netlist::flatten()` (names and every pin's net) and the converter. Wording
  in `lib.rs`, `elab.rs`, `compare.rs` and the README now says what is independent (all code) and
  what is shared (the specification text, the data models, `CellKind::from_name`/`FlopKind::from_name`,
  covered by `gate.primitives.correct`).
- A bound on instances (`MAX_INSTANCES`, `TooBig("instances")`) and on name-clash probes
  (`MAX_PROBES`): a chain of modules that each instantiate the next twice now stops at once.
- `check` refuses a flat value whose primitives have the wrong shape (`Refusal::Invalid`: a cell with
  a trailing id, a flip-flop with a pin its kind does not have).
- Repeated declarations (including a name used as input and output) are `SourceDefect`s. The clock
  and reset rules of HNLF 5.1 step 8 are documented as not checked on the source.
- `Checked` gains `nested` and `depth`.
- Tests: R and S pins swept; the refusal class pinned in the rename and clash tests.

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
