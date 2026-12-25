# ingot4-abc-votes

An independent external vote on the Ingot-4 SAT obligations: **ABC re-decides each miter**, from the AIG, with no
code in common with the in-repository encoder, solver or DRAT checker (`code/specs/VER18-hardware-proofs.md`
section 6.8, slice A3 of the assurance epic #22223, issue #22226).

`ingot4-proofs` has the in-repository SAT solver refute the miter of every block claim and the in-repository
checker accept the refutation. Both sit behind the same Tseitin encoder. This program writes the AIG of each of the
28 SAT obligations of `ingot4-proofs/receipts/blocks.txt` (the `comb-equiv` and `step-equiv` miters of the eleven
blocks, their eight reset claims, the stack-pointer invariant's base and step rows, and the three pure mod-3 stack
claims stated under it) as binary AIGER, one output, `Env AND Inv AND Bad`, and has `yosys-abc` ask whether that
output can be 1. The words are *agree* and *disagree*. It is an external vote: it raises no row's rung, and nothing
here is a proof (no claim in this repository reaches that word).

```
 LOCAL, needs yosys-abc                       CI, needs nothing external
 ----------------------                       --------------------------
 sh votes.sh                                  cargo run --release -- check
   ingot4-abc-votes gen    -> <row>.aig         regenerates every .aig in memory, hashes it,
   yosys-abc: iprove, dsat on every file        re-solves it with the in-repository solver and
   ingot4-abc-votes record -> receipts/         compares with receipts/abc-votes.txt byte for byte
                              abc-votes.txt
```

## What is voted on

All of these are one-clock transition obligations: the state bits are inputs of the cut AIG, so each is a
**combinational** question and ABC's combinational engines decide it. No sequential engine (`pdr`, `dprove`) is
needed; the AIGs are built by `hw_proof::obligation_aigs`, the same builder the prover uses, from
`ingot4_proofs::jobs`, so there is no second description of the obligations. The whole-CPU `refine` receipts
(`receipts/cpu.txt`, `cpu-frame.txt`) are **not** exported: their obligation is built from several graphs and
`obligation_aigs` refuses them.

Each AIGER file is decoded again and compared with the AIG it was written from before it is trusted
(`aiger::export_checked`), because the exporter is new code: every decoded gate must be the operand pair of the AIG
node it was written from, and its value must equal that node's value on sampled vectors. The comparison is per gate
because a miter's output is 0 on every input, so an output-only comparison would compare 0 with 0.

## The two ABC engines and the controls

```
read_aiger F; strash; iprove     "UNSATISFIABLE" (output is constant 0) / "SATISFIABLE (output = 0)"
read_aiger F; strash; dsat       "UNSATISFIABLE" / "SATISFIABLE"
```

Two different engines must say the same thing as the in-repository solver. Every obligation also has a **control**:
the first single-gate sabotage (`hw_proof::mutants`; for a reset-image obligation the flip-flop edits first, then the
whole reset network inverted at once, as the prover offers it) whose obligation the in-repository solver finds
satisfiable. It is exported the same way and ABC must also say *satisfiable*. A vote that cannot say no is not a vote.

## The receipt

`receipts/abc-votes.txt`: one `miter` row and one `control` row per obligation (56 rows). Each carries the SHA-256 of
the AIGER file, its input and gate counts, the SHA-256 of the DIMACS of the CNF (for a `miter` row it equals the `cnf`
field of the same row in `blocks.txt`, which `check` requires), our verdict and ABC's two. A `miter` row reads
`unsat` three times, a `control` row `sat` three times. `record` refuses to write anything if any verdict differs from
ours; `check` refuses a committed receipt in which any does.

## Running

```sh
# CI-safe, no external tool: fails on one stale byte or any disagreement
cargo run --locked --release -q -- check

# local, with yosys-abc (ABC=/path/to/abc to name it) installed
sh votes.sh /some/work/dir
```

`votes.sh` is orchestration only. Every file it feeds ABC comes from `gen`, and every verdict is read, compared and
recorded by `record`.

### Why CI does not run ABC

The CI image has no ABC (nor Yosys). The vote is run locally and its receipt committed; CI runs `check`, which
regenerates the AIGER files and fails if they no longer hash to the committed receipt. A change to a netlist, a
specification, the engine or the exporter makes `check` fail until `votes.sh` is rerun where `yosys-abc` exists and
the new receipt is committed. `check` cannot tell whether ABC was ever run; it shows only that the recorded rows
are for exactly these bytes and match the in-repository verdict. `votes.sh` must be rerun locally.

## Dependencies

All in the repository: `ingot4-proofs` (the jobs and the committed block receipt), `hw-proof`, `hnl-flat`,
`bit-blaster`, `cdcl-sat`, `sha256`. No third-party crate is named in `Cargo.toml`. Licence: MIT.
