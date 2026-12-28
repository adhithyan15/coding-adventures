### Added (VER04y slice 6b: what a system built from Warrant machines needs)

- `prove_system` now proves the invariant of a claim over a system with no reset pin: rows
  `<id>/inv/base` (every `Inv` conjunct holds at every state `I.init` allows) and
  `<id>/inv/step` (from a state satisfying `Inv`, one clock keeps it). The `refine` row cites
  `init`, `inv/base` and `inv/step`. Slice 6a refused such a claim, so the premise is still never
  assumed without its rows. A claim with no invariant says `inv=none` in its `iface`.
- `TransitionSystem::description` (default `None`) and `SystemDescription`: a system built from a
  document of machines adds the `impl=`, `spec=`, `layout=` and `shared=` parts of VER04y 7.1 to
  its rows, and its `refine` row carries the labels of VER04y 7.5 (`label_warrant`).
- Labels `LABEL_INDUCTION_SYSTEM`, `LABEL_WARRANT_OBSERVED`, `LABEL_WARRANT_NO_OUT`, and
  `is_warrant_label`.
- `Form::InvBase` and `Form::InvStep`, offered to `TransitionSystem::controls`.

Netlist claims are unchanged, and so are their receipts.

### Changed

- A refuted obligation of a system with no reset pin now names the first conjunct that fails
  alone, in the order (a), (b), (b'), (c), (d), (e). Netlist counterexamples are unchanged.
