---
category: CI & GitHub Actions
---

# Normalize expression whitespace without normalizing shell or output values

A Books workflow contract test compared a folded job condition with a single
space between expression tokens. The indented continuation lines retained
extra spaces, so the test failed even though the expression tokens matched.

Compare expression tokens after whitespace normalization when the contract is
about the condition itself. Keep the exact environment/output strings and
literal shell body unchanged: trimming the detector value would incorrectly
accept `false `, and rewriting a shell body can change the behavior under test.
Exercise both expression extraction and real unmodified shell execution.
