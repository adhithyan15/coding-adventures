---
category: Rust
---

# ABC reads binary AIGER only, so an exporter that writes .aag gets an empty network and no error from the vote script

`yosys-abc` (ABC 1.01) refuses the ASCII AIGER spelling: `read` says "Generic file reader requires a known file
extension" for `.aag`, and `read_aiger` on an `aag` header says "Wrong input file format"; the following command then
prints "Error: Empty network" and nothing else. A vote script that only greps the log for `UNSATISFIABLE` would
read that as "no verdict" at best and, written carelessly (`grep -q SATISFIABLE`), as a vote.

What to do: write the **binary** format (`aig M I 0 1 A`, deltas as 7-bit varints, inputs numbered first, gates in
topological order, `lhs > rhs0 >= rhs1`), read it back in the exporter and simulate it against the source graph before
hashing it, and parse the verdict from a line that *starts* with `UNSATISFIABLE` or `SATISFIABLE` (`SATISFIABLE` is a
*substring* of `UNSATISFIABLE`, so a `contains` test would turn every refutation into a satisfying answer), requiring exactly one such line per log. A missing or garbled log must fail the
record step, never default to a verdict. See `code/programs/rust/ingot4-abc-votes`.
