# hnl-flat-votes

The external **Yosys vote** on the HNL flattener (`hnl_flat::from_netlist`, which calls
`Netlist::flatten`), for the open assumption `tcb.hnl.from-netlist-correct` (VER18 sections 3.2 and
9.2; issue #22227 under the epic #22223). It follows the pattern of `hnl-verilog-votes`.

`hnl-flat-check` (a package) removes the trust in the flattener for a given netlist by a second reading
of the specification, in Rust. This program asks a tool that shares no code with either:

```text
 HNL source (hierarchical) --hier.rs--------------> <name>.hier.v    one Verilog module per HNL module
        |                                                  |
        |                                  yosys: proc, hierarchy, flatten      <- Yosys flattens it
        |                                                  |
        +--from_netlist--> FlatNetlist --hnl-verilog--> <name>.flat.v   <- we flattened it
                                                           |
              rename the flip-flop registers to the flat names, then
              equiv_make, equiv_simple, equiv_induct, equiv_status -assert
```

`equiv_induct` settles the matched pairs (output bits and flip-flop state) by induction with no
initial-state constraint; the vote's wording is "Yosys reports equivalent" (`equiv_status -assert`
passes), never "proved". The words are "checked" and "agree"; the vote is **external** and raises no
rung of the evidence ladder (VER31: tested < bounded < exhaustive < checked).

## Why a new program and not `hnl-verilog-votes`

That program votes on the Verilog *writer* (flat netlist against an AIG gold model, Icarus, Verilator,
sky130), with one record per flat design. This vote needs a hierarchical writer, a different gold (Yosys's
own flattening), a flip-flop pairing step, and different mutants (faults of a flattener, applied to the
flat file). Putting it there would make a change to the flattener invalidate the writer's records and
the reverse. The two programs share the pattern, not the code.

## Corpus

Fifteen designs (`cargo run -q -- list`): the **thirteen netlists the Ingot-4 proofs cite** (`alu`,
`decoder`, `jcn`, `pc8`, `pc12`, `acc`, `stack8`, `stack12`, `stack3`, `regs`, `regs4x1`, `cpu_w8`,
`cpu_w12`, built by the generators `ingot4-proofs` uses, so their `hnlf-sha256` is the one in
`ingot4-proofs/receipts/*.txt`), `reference` (a hand-written hierarchy with an unconnected child
port, clashing joined names, all four flip-flop kinds, constants, all 19 cell kinds) and `wide`.

## Running

```sh
# CI-safe, no external tool: fails if a record is stale or records a failed vote
cargo run --locked -q -- check

# local, with yosys installed
sh votes.sh [/some/private/work/dir]   # records go to results/ next to the script
```

`votes.sh` is orchestration only: `hnl-flat-votes gen` writes every file Yosys reads, `votes.sh` runs
it, `hnl-flat-votes record` writes `results/<name>.json`. `check` cannot tell whether the recorded
outcomes were produced honestly; it guarantees only that they were produced for exactly these bytes
(the same limit as `hnl-verilog-votes`).

## Negative controls

For every design the same script is pointed at mutants of the **flat** file, each one edit of one
primitive: `crossed_net` (an input of a cell that drives an output bit or a flip-flop input is read
from another net), `swapped_binding` (the A and B pins of a multiplexer exchanged), `dropped_cell` (such
a cell replaced by a constant), `wrong_kind` (such a cell becomes its negation), `crossed_flop_d` (a
flip-flop's D reads another net) and `flop_kind` (a flip-flop gains or loses its asynchronous reset).
A design gets each class that applies to it (72 mutants over the 15 designs; the accumulator has a
multiplexer, so it gets `swapped_binding`, but none of its cells has a negated counterpart, so it has no
`wrong_kind` and gets five). Yosys must reject every mutant, or the vote says nothing. Each record binds
the Verilog and script hashes of every mutant, so changing how mutants are made forces a new vote.

## What is independent, and what is not

* **Independent of the flattener and of `hnl-flat-check`:** the hierarchical Verilog writer
  (`src/hier.rs` never sees a flat netlist) and Yosys's own flattening, which is the gold side.
* **Not independent of `hnl-flat-check`:** the plan takes the order and instance paths of the
  flip-flops from `hnl-flat-check`'s elaboration, to pair registers by name. A slip there would make
  the pairing fail loudly, not pass quietly, but the pairing is not an independent derivation.
* **Not checked by the vote:** symbol names. The names the flat Verilog gives its registers are the
  ones the renaming step pairs, so a wrong symbol name that matched the rename would pass; only
  `hnl-flat-check` compares symbols.

## What the vote does not show

That the two Verilog writers are right where they would agree on a mistake; that Yosys is; anything
about state encodings that the pairing does not reach. The renaming step can only make the comparison
fail, never succeed.

## Tying the records to the proofs' receipts

`check` is a no-tool check that every record's *binding fields* (the HNLF identity and the hashes of the
Verilog and the scripts, the mutants' included) match what the current sources regenerate. This program
builds its thirteen cited netlists with its own constructors, so two tests tie them to `ingot4-proofs`
from both sides: `tests/votes.rs` here reads `ingot4-proofs/receipts/*.txt` (every voted cited netlist
must be cited, and every cited non-derived identity must have a vote), and `tests/flatten.rs` there
reads `results/*.json` (every netlist checked by `check-flatten` must have a record). The build tool
has no way to declare a cross-package file input, so each test runs when its own package builds; an
edit on one side that breaks the tie is caught by the next run of the other.

## Dependencies

All in the repository: `hnl-flat` (feature `hnl`), `hnl-verilog`, `hnl-flat-check`,
`gate-netlist-format`, `hnl-builder`, `hnl-bricks-mem`, `ingot4-netlist`. No third-party crate is
named in `Cargo.toml`. Licence: MIT.
