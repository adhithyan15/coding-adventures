### Add the VER18 hardware proofs specification

- Added `code/specs/VER18-hardware-proofs.md` (spec only, issue #20796): the contract between an HNL netlist and a SAT miter for the Ingot hardware track. It defines the HNL-to-AIG semantics (every built-in cell, the flop cut with asynchronous reset/set, rejected cells), two independent engines that must agree, the claim kinds and methods (`enumerated`, `sat-drat`, `induction(k)`) with their VER31 rungs, the miter shape with the negated property derived from the transition, variable-cycle refinement with `K` clocks per instruction, the mandatory sabotage control and the enumeration-versus-SAT calibration rule, the committed receipts file with `gen`/`check` and findings `HW01` to `HW10`, the assumption ids a claim depends on plus proposed new ids, composition against the ten VER29 section 14 conditions, budgets and the opcode-class case split with a coverage obligation, and an Ingot-4 worked example.
- `code/specs/VER-BACKLOG.md`: the VER18 row now points at the new file.
- Soundness amendments from an independent review (section 14.1 of the spec): mandatory memory-port observation in refinement, citation closure for emitted claims, per-conjunct controls, a before-boundary check, and tightened invariant, composition and case-split rules.
- Amended to bind to HNLF (`hnl-flat-format.md`, #21039), the canonical flat netlist format:
  - a receipt's `netlist` and `module-sha` are now `hnlf-sha256` identities, and each block binds to its own HNLF file;
  - `hnl-aig` reads HNLF, and its AIG input and state orders are HNLF id orders, with the clock skipped;
  - R10 is the per-pin id comparison;
  - the hierarchy separator is `_`, as `flatten()` emits it;
  - the trust id `tcb.hnl.flatten-correct` becomes `tcb.hnl.from-netlist-correct`.
