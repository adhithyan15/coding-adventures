## [Unreleased] - adj-verify fails closed

- `adj-verify` fails closed (ADJ-REASON-MATH §E.5.1). It now reports
  `verified: false`, exit 1, with a `reason`, when no proof step or computation
  was checked (empty file, a query nothing can prove) and when the program uses
  constructs it does not re-check, listed in `unchecked` (constraints, state
  machines, range/interpolated/nearest lookups).
- Defeated and conflicting answers are listed in `precedence` and counted in
  `totals`, including for a query that names only the defeated value.
- `totals.quotes_unverified` makes missing quote pins visible. They still do not
  fail a run.
- One existing test changed: a formula program with no query computes nothing, so
  it is now `nothing_checked` rather than `verified: true`.
- A ground query with no proof step now fails a run even when other work was
  checked (`unproven_query`). Withheld formulas are listed in `unchecked`.
  The precedence search runs only for `functional` predicates and gives up
  above 256 proofs.
- A library file with no query checks nothing, so it is now `verified: false`.


- `adj-verify` also fails on a fabricated quote under a contribution's
  evidence, and lists as unchecked: a precedence search that ran out of budget
  or whose context order was truncated, a truncated evidence search
  (`evidence:<term>`) and a gate that could not be evaluated
  (`evaluation:<slot>`).
- Every observed fact's quote is audited, so a fabricated input to a symbolic
  solve, gate threshold or formula guard fails; `totals.facts_unconfirmed` is
  new. Search budgets charge term sizes.
- Quotes of formulas on a gate's right-hand side are audited. Repeated
  observations no longer make evidence checking quadratic, the context order is
  derived once per run, and each snapshot is validated once.

