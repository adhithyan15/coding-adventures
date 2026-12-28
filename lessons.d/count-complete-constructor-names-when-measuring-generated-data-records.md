---
category: Testing & coverage
---

# Count complete constructor names when measuring generated data records

A generated-data test expected 72 `Spec` constructors but found 504 by searching
for `Spec { id:`. That substring also occurs in all 432 `TextSpec` constructors.
The generated fixture and emitter were correct; the counting assertion was not.

Match a complete constructor identifier with its surrounding syntax, or parse
the generated records. Here the emitter puts each `Spec` at a new line, so the
test counts that anchored constructor separately from `TextSpec`. Retain the
initial failed diagnostic separately from the corrected passing test run, and
do not change a frozen fixture to satisfy an imprecise selector. In a sparse
checkout also materialize `lessons.d/_meta.md` before calling `lessons.py new`
with its explicit `--dir`; the helper reads category definitions from that file.
