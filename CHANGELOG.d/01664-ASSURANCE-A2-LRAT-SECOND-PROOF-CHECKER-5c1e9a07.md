### A2 slice 1: an LRAT certificate and a second, independent proof checker

Issue #22225. `cdcl-sat` records LRAT (hinted) certificates next to DRAT, a new
dependency-free crate `lrat-check` checks them (no code shared with
`drat-check`), and `hw-proof` runs both checkers on every UNSAT row: any
disagreement fails with HW04. VER11 gains section 8. No receipt byte changes.
`tcb.drat.checker-correct` stays open; `cake_lpr` as an external vote and the
assurance-report wiring are follow-ups.

Review round 1 (independent soundness review: NEEDS-FIXES). `lrat-check` gets its
own kernel tests (contract cases plus a guided differential fuzz with a
brute-force oracle; two unsound hand-made mutants are killed), a DIMACS reader
rewritten with a different design and stricter rules (no `%`, comments only
between clauses), rejection of any step after the empty clause, and a cap on
deletion entries. `hw-proof` applies `max_check_work` to the LRAT work too,
sizes its CNF guard by the stricter checker, and gains a reader differential
test. Independence wording corrected everywhere: separately written kernel and
readers; the formula text from `cdcl_sat::write_dimacs` is a common-mode input
and a remaining limit.

