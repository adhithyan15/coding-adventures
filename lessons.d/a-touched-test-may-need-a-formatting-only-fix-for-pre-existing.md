---
category: Python
---

# A touched test may need a formatting-only fix for pre-existing lint debt

Ruff rejected an existing implicitly concatenated Cargo-fixture string in the
conformance runner test while source-boundary counts/digests were being updated.
The original base contains the identical string block; the inventory change
had not introduced it. A modified file still needs to satisfy its lint check.

Verify the baseline and add explicit parentheses around that one string value.
The parsed AST and string bytes must stay identical. Do not insert a comma,
change the fixture meaning, apply an unsafe automatic fix, or suppress the
rule; record the scoped formatting correction and rerun lint.
