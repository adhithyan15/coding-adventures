# Dart UTF-16 scanner range proof

Run from the repository root with the repository-pinned Python, Ruff, and Go
tools, or override each executable for another environment:

```sh
HWEB_GO=/path/to/go/bin/go \
  /path/to/python3 code/packages/dart/historical-web/verification/sat_utf16_advance.py
HWEB_GO=/path/to/go/bin/go \
  /path/to/python3 -O code/packages/dart/historical-web/verification/sat_utf16_advance.py
/path/to/ruff check code/packages/dart/historical-web/verification/sat_utf16_advance.py
```

The model is anchored to the code-unit loop in
[`../lib/src/historical_web.dart`](../lib/src/historical_web.dart):
`_invalidScalarOffset` reads `source.codeUnitAt(i)`, checks high units in
`0xD800..0xDBFF`, checks the following unit in `0xDC00..0xDFFF`, and advances
`i` by two only when `i + 1 < source.length`. Let
`remaining = source.length - i`; the loop establishes `remaining >= 1`, and the
next-unit check is equivalent to `remaining >= 2`. The CNF bit-blasts the
64-bit signed-nonnegative `remaining - 2` transition and asks whether it can
be negative after the guard. It also removes that guard in a negative control,
which admits `remaining = 1` and returns SAT.

A second CNF models both inclusive source ranges as unsigned comparator
circuits, then compares them with an independent six-bit prefix mask: high
surrogates have bits 15..10 equal to `110110`, and low surrogates have them
equal to `110111`. The exact range-vs-mask mismatch query is UNSAT. Widening
the high range through `0xDC00` or changing the high prefix to the low prefix
produces SAT counterexamples.

Results: legal range case SAT; guarded underflow UNSAT; guard-disabled
underflow SAT; classifier miter UNSAT; each classifier mutant SAT. The Go
bridge is the repository SAT solver at
`code/packages/python/historical-web/verification/go_sat`.

These are bounded proofs of the classifier formulas and step interval. They do
not prove Dart VM string representation or end-to-end HTML parsing. The range
miter formalizes the exact unsigned comparisons in Dart source and proves them
equivalent to a separately expressed prefix mask; it assumes code units are
16-bit unsigned values. The range proof assumes `String.length` and indices are
nonnegative signed 64-bit values, as on the Dart VM, and that the immutable
string length bounds `codeUnitAt` indices.
