---
category: Testing & coverage
---

# A parity corpus count must include pinned and generated inputs

The Perl parity audit prepended 14 shared sources to 5,000 generated documents,
then still checked the subprocess output against the generated-only count. The
adapter correctly returned every tree, but the audit stopped before comparison.
Use one `sources` list for dispatch, output-count validation, and iteration; report
the pinned and generated subtotals separately from the total.
