### Added
- **The CNF encoding made checkable (VER18 6.7, assurance epic #22223, slice A3 #22226)**.
  * `obligation_aigs(claim, net, limits)` and `ObligationAig { id, aig, roots }`: the AIG form of
    every SAT obligation of a claim, before Tseitin (`comb-equiv`/`step-equiv`: `<claim>/miter`;
    `reset`, `invariant`, `bmc`: one per row, from the same `Ob::build` and `row_id` the prover
    uses). `roots` is the list of edges the CNF asserts as unit clauses, in assertion order, so
    the CNF is the Tseitin encoding of their cones and the obligation holds exactly when
    `AND(roots)` is constant 0. `refine` claims are refused (`HW10`), as for `obligation_cnf`.
    Additive: no receipt, row or digest changes.
  * `tests/cnf_encoding.rs` (no solver): for every one of the 19 cell kinds (1 to 4 pins), the four
    flip-flop kinds (state variable, next-state variable, reset priority), every AND operand and
    root inversion, the constant and input nodes, and the bit-vector operations `and or xor add
    sub eq ult ite` at widths 1 to 4, the CNF's satisfying assignments (every variable tried, the
    auxiliary ones included, or unit propagation where the circuit is too wide to enumerate) are
    exactly the truth table, one model per row. The real claim path (`obligation_aigs` replayed
    through `Tseitin`, equal to `obligation_cnf`) is checked on all 19 cells. The judge is itself
    tested against a missing, a wrong, an extra and an OR-for-AND clause. Rung: `exhaustive`.
  * `tests/obligation_aigs.rs`: for a comb, reset, invariant (base and step per conjunct), bmc and
    step-under-invariant claim, the SHA-256 of the DIMACS of the replayed CNF equals the `cnf` field of the row
    `prove` writes, id for id; `refine` and second-form `reset` claims, unimportable netlists and bad limits are
    refused.
- Review round 2: `tests/obligation_aigs.rs` also compares the step-under-invariant digest with the row `prove` writes; README
  no longer says a committed test mutates the real encoder (that was a manual check).
