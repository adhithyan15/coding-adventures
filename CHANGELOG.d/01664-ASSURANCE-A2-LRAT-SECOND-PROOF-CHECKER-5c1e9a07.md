### A2 slice 1: an LRAT certificate and a second, independent proof checker

Issue #22225. `cdcl-sat` records LRAT (hinted) certificates next to DRAT, a new
dependency-free crate `lrat-check` checks them (no code shared with
`drat-check`), and `hw-proof` runs both checkers on every UNSAT row: any
disagreement fails with HW04. VER11 gains section 8. No receipt byte changes.
`tcb.drat.checker-correct` stays open; `cake_lpr` as an external vote and the
assurance-report wiring are follow-ups.
