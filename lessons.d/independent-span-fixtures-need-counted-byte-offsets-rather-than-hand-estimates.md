---
category: Testing & coverage
---

# Independent span fixtures need counted byte offsets rather than hand estimates

The first SourceMap/extern structured-refusal tests hand-estimated literal
offsets two bytes early. The independent exact-slice assertion failed and the
receiver correctly refused those positive fixtures. Counted byte offsets are
46..67 and 66..87 for these fixed ASCII roots. Verify each retained numeric
region slices to the complete expected literal, separately from the receiver's
index calculation, before using it as a positive diagnostic witness. Do not
weaken the predicate or derive every assertion from its own output.
