# coding_adventures_drat_check (Dart)

The trusted kernel for SAT proofs: a forward DRAT checker (RUP +
RAT) with its own strict DIMACS reader. The Dart lane of the Rust
`drat-check` crate (VER11).

```dart
import 'package:coding_adventures_drat_check/drat_check.dart';

// (x1 ∨ x2)(x1 ∨ ¬x2)(¬x1 ∨ x2)(¬x1 ∨ ¬x2) is UNSAT.
final formula = 'p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n';

// Learn (x1), then the empty clause.
final ok = checkDrat(formula, '1 0\n0\n');
assert(ok.lemmas == 2);

// Skipping the lemma is not a proof: the empty clause is not RUP yet.
try {
  checkDrat(formula, '0\n');
} on NotImplied catch (e) {
  assert('$e'.contains('neither RUP nor RAT'));
}
```

## API

- `checkDrat(formula, proof)` — check with the default [Limits];
  returns [Accepted], throws [Rejection].
- `checkDratWithLimit(formula, proof, maxVars)` — custom variable
  limit, default work budget.
- `checkDratWithLimits(formula, proof, limits)` — full control:
  variable indices above `limits.maxVars` (capped at
  [maxVarLimit]) are rejected, as is a proof needing more than
  `limits.maxWork` literal visits.
- `parseFormula(text, maxVars)` / `parseProof(text, maxVars)` —
  the kernel's private strict readers; throw [ParseError].
- `Database` (`add`/`delete`, `isRup`/`isRat`), `runCheck`, and
  [Outcome] — the checking core, public so the reference's own
  white-box tests port directly (the reference keeps them
  crate-internal). Behavior is identical either way.
- Literals are `int` codes, `2·var + sign`: [negLit], [litVar],
  [litToDimacs].

Errors carry the reference's exact texts: every [ParseError] and
[Rejection] message is verbatim, including the strict-integer
grammar (`-?(0|[1-9][0-9]*)`, no `+`, no leading zeros, `-0`
rejected) and the `u64`-wide header counts.

Two deliberate platform notes: work and limits are 64-bit signed
(the reference counts in `u64`; only absurd budgets past int64
differ), and header clause counts stay wide ([BigInt]) so mismatch
messages print exactly.

## Validation

- **Unit** (`test/parse_test.dart`, `test/check_test.dart`,
  `test/drat_check_test.dart`): mirrors all 20 reference tests —
  literal codes, integer strictness, both readers, the RUP/RAT
  examples, deletion and propagation behavior, exact work counts
  (16 and 10), budget exhaustion, RAT extension, and every facade
  verdict.
- **Edge** (`test/edge_test.dart`): 15 tests — hostile headers
  (absurd counts, negative caps, token shapes), line plumbing
  (`%`, CRLF, comments, Rust-only whitespace, multi-line steps),
  and checker edges (empty-clause formulas, breaking deletions,
  the u32 code boundary, proof-only variables, work determinism,
  budget monotonicity).
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — formula/proof text round-trips,
  deletion symmetry, vacuous RAT, budget shape.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; only [Rejection] escapes and every
  verdict is deterministic. Ad-hoc 20,000-iteration runs over two
  more seeds: zero crashes.
- **Differential**: 6,000 randomized (formula, proof, limits)
  cases against the compiled Rust reference through twin drivers,
  byte-comparing the full verdict line (acceptance counters and
  work included): zero mismatches.
- **Coverage**: 100% lines and all callable functions (the
  lone miss is the synthetic `StepKind` enum constructor, which
  cannot be invoked).
