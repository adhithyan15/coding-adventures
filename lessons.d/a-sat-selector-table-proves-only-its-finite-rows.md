---
category: Testing & coverage
---

# A SAT selector table proves only its finite rows

A source-linked verifier claimed to prove an arithmetic guard up to the machine integer limit. Its SAT input selected rows from a hardcoded candidate table. The formula contained only those constants, so its UNSAT result covered the selected rows. It contained no symbolic integer or arithmetic expression. A row at the maximum value checks that input alone.

For a range-wide claim, enumerate the complete finite domain and identify the result as exhaustive enumeration, or model the input and arithmetic symbolically at the widths claimed. Build the guard and operation from pinned source or an independently checked derivation, assert that their results differ, and require UNSAT. A weakened guard or arithmetic mutation should produce SAT. Keep representative compiled calls, finite transition tables, exhaustive domain sweeps, and symbolic bit-vector miters as separate evidence categories in the receipt.

The related [[a-sat-miter-must-derive-its-negated-invariant-from-the-transition]] lesson covers a miter that assumes its own postcondition. This lesson records a different scope issue: a valid miter over selected constants covers the values represented in its table.
