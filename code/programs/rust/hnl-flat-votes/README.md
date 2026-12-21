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

`equiv_induct` proves the matched pairs (output bits and flip-flop state) by induction with no
initial-state constraint. The words are "checked" and "agree"; the vote is **external** and raises no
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
sh votes.sh /some/work/dir
```

`votes.sh` is orchestration only: `hnl-flat-votes gen` writes every file Yosys reads, `votes.sh` runs
it, `hnl-flat-votes record` writes `results/<name>.json`. `check` cannot tell whether the recorded
outcomes were produced honestly; it guarantees only that they were produced for exactly these bytes
(the same limit as `hnl-verilog-votes`).

## Negative controls

For every design the same script is pointed at up to three mutants of the **flat** file, each one edit
of a cell that drives an output bit: `crossed_net` (an input read from another net),
`swapped_binding` (the A and B pins of a multiplexer exchanged), `dropped_cell` (a cell replaced by a
constant). Yosys must reject every mutant; a proof that cannot fail would say nothing.

## What the vote does not show

That the two Verilog writers are right where they would agree on a mistake; that Yosys is; anything
about state encodings that the pairing does not reach. The renaming step can only make a proof fail,
never succeed. Whether a committed record's identities equal those in the `ingot4-proofs` receipts is
not enforced by CI (it would be a cross-package file read); `ingot4-proofs check-flatten` binds the
receipts to the netlists, and this program binds its records to the same netlists by construction.

## Dependencies

All in the repository: `hnl-flat` (feature `hnl`), `hnl-verilog`, `hnl-flat-check`,
`gate-netlist-format`, `hnl-builder`, `hnl-bricks-mem`, `ingot4-netlist`. No third-party crate is
named in `Cargo.toml`. Licence: MIT.
