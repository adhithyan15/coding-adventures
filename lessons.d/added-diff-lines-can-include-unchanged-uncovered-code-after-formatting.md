---
category: Testing & coverage
---

# Added diff lines can include unchanged uncovered code after formatting

An independent receipt-experiment audit initially asserted that every
count-bearing added hunk row had executed. It failed on four rows in an existing
iteration-limit refusal body: adding a typed reporting argument had reformatted
the surrounding call, so Git presented the unchanged visitor as added lines.
The source coverage itself was accurate; the audit's interpretation was too
broad. The actual new literal selector and optional metadata rows were covered.

Preserve the raw uncovered rows and compare their behavior with the baseline.
Report new behavior coverage separately from added textual hunk coverage. Do not
silently exclude the reformatted rows, call all changed lines covered, or add
metric-only tests. The corrected offline audit retained the inherited gap and
independently reconstructed all source row counts and native profile identities.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
