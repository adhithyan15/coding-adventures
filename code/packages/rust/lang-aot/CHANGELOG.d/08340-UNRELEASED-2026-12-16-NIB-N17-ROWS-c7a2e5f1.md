## Unreleased - 2026-12-16 (nib-conformance: NIB00 N17 rows, #21520)

* The Nib frontend now implements NIB00 0.3.0 N17 (the conversion built-ins
  `lo`, `hi`, `widen`, `digit` and `nib.E28-mixed-precedence`), and the
  nib-conformance corpus has rows that exercise it.
* **Run rows** (family `conversions`, `parens-precedence`): every built-in on
  literal, variable and parameter arguments at the boundary values (`lo(0xFF)`,
  `lo(16)`, `hi(0xF0)`, `hi(15)`, `widen(15)`, `digit(9)`), nested built-ins,
  built-ins inside operators, conditions and loops, an argument with a side
  effect, the "not a call-graph edge" chain, every byte through `lo` and `hi`,
  `(widen(hi(x)) << 4) | widen(lo(x))`, and the accepted E28 shapes (same level,
  parenthesised, unary and comparison children).  The expected value of every
  row is whatever the `nib-semantics` oracle computes; nothing is hand-written.
* **Refusal rows**: E07 and E08 for each built-in (including nested wrong
  types), E01 for each literal range, E02 for a result used at the wrong type,
  E11 and E12 for every name clash, E09 for the name as a value or assignment
  target, E24 and E18 for a built-in call in a constant position, E23 for a
  void argument, and 23 E28 shapes (every operator pairing class, inside
  parentheses, in every statement position, globals, `for` bounds, arguments).
* `defects.rs`: the `E28 => #21520` attribution is removed; E28 is enforced, so
  an E28 row that stops being refused is `NEW`.
* Rows that use `hi` (it lowers to `shr`) or a shift carry the `shift` tag, so
  the LLVM column's missing shifts are attributed to #21477, as for every other
  shift row.  No backend was changed.
* The ledger and the feature table are regenerated: the six existing E28 rows
  move from `accepted-but-should-refuse` to `refused-ok`.
* `n17-digit-of-bcd-sum` (tag `bcd-arith`): `digit(x + x)` and `digit(x +? x)` for
  `x: bcd = 9` are 8 and 9 in the oracle and 18 on every backend, because bcd `+`
  and `+?` are not decimal-adjusted (#21473); `digit` inherits that and adds no
  mask.  The ledger records those eight cells as `wrong-result #21473`.
