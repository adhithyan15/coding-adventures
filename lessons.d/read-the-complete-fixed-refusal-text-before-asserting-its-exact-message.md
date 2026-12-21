---
category: Testing & coverage
---

# Read the complete fixed refusal text before asserting its exact message

An original-byte boundary test expected "definition inventory is noncanonical"
while the unchanged reader actually reports "definition inventory encoding is
noncanonical". The intended refusal happened, but the exact-message assertion
correctly failed. The source inspection had stopped before the final guard.

Read the complete decisive branch and copy its fixed message exactly. Correct
the test against the existing contract instead of changing production wording
or weakening the assertion to hide a mismatch. Rerun the focused test and keep
the failed attempt distinct from the corrected result.
