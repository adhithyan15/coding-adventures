# `lrat-check`

A second, independently written **SAT proof checker**: a small,
dependency-free **LRAT** (hinted RUP) checker. **VER11 part 3**
([`code/specs/VER11-drat-proofs.md`](../../../specs/VER11-drat-proofs.md),
section 8).

## Why it exists

Every certificate-backed hardware-proof row is a SAT miter whose UNSAT answer
comes with a DRAT certificate that [`drat-check`](../drat-check) accepts. That
makes `drat-check` a single point the rows rest on (the open assumption
`tcb.drat.checker-correct`). This crate is a second look at the same UNSAT
answer, in a different certificate format, with code that shares nothing with
`drat-check`. If both accept, a false UNSAT needs two unrelated checkers to be
wrong in the same way. It does **not** close the assumption: an external
checker (`cake_lpr`) is a follow-up.

```text
  formula ──► cdcl-sat ──► UNSAT + DRAT ───────► drat-check ──┐
     │            └──────► UNSAT + LRAT (hints) ► lrat-check ──┴─► both must accept
     └─────────────────────────────────────────────────────────┘
```

The solver is untrusted: it writes the hints, this crate checks them.

## What it checks

LRAT adds **hints** to every added clause: the ids of the clauses unit
propagation uses to refute the clause, in order.

```text
  p cnf 2 4 / 1 2 0 / 1 -2 0 / -1 2 0 / -1 -2 0    clauses 1..4
  5 1 0 1 2 0      add clause 5 = (x1); hint 1 forces x2, hint 2 is falsified
  6 0 5 3 4 0      add the empty clause; 5 forces x1, 3 forces x2, 4 is falsified
  6 d 1 2 0        delete clauses 1 and 2   ("<newest id> d <ids> 0")
```

| Step | Accepted when |
|---|---|
| `id lits 0 hints 0` | `id` is above every earlier id and the formula's clause count; assuming the lits false, each hint (in order) is unit (assign it) or falsified; the last hint is falsified and none follows it |
| `id d ids 0` | `id` is the newest clause id; every listed id is present |
| the proof | adds the empty clause |

Because the producer already found the propagation, checking one step is a
single pass over its hint clauses: linear in the hints, no watch lists, no
search.

**Only RUP is supported.** A negative hint (the RAT extension) is refused with
a clear error. The solver in this repository never needs RAT.

Rejected: truncated lines, a missing `0`, non-integer tokens (`-0`, `+1`,
leading zeros, non-ASCII digits), non-UTF-8 bytes, ids that do not strictly
increase or do not clear the formula, hints to unknown or deleted clauses,
hints that are neither unit nor falsified, hints after the conflict,
tautological lemmas, deletions of absent clauses, and proofs without the
empty clause.

## Design for auditability

- **No dependencies at all.** Not on `drat-check`, not on the solver. It has
  its own DIMACS and LRAT readers (`src/parse.rs`) over bytes.
- **`src/check.rs` is the kernel**, explained inline.
- **Bounded.** Variables are capped (default 2^20, hard cap 2^30), clause
  counts are capped (default 2^24) and work is capped (default 2^32 literal
  visits, like `drat-check`). Running out only ever rejects.

## Usage

```rust
let formula = "p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n";
let ok = lrat_check::check(formula, "5 1 0 1 2 0\n6 0 5 3 4 0\n").unwrap();
assert_eq!(ok.lemmas, 2);
assert!(lrat_check::check(formula, "6 0 1 0\n").is_err());
```

## Tests

`tests/contract.rs` (one test per rule), `tests/hostile.rs` (truncation at
every byte, single-byte corruption, huge numbers, non-UTF-8, reused and
duplicate ids, hints to deleted clauses, slow-proof budget) and
`tests/soundness.rs` (random proofs against satisfiable formulas, none may be
accepted). The solver-produced corpus lives in `cdcl-sat`'s tests and in
`hw-proof`, which run both checkers on every certificate row.
