---
category: Testing & coverage
---

# A Python test function name can shadow an earlier test silently

Two top-level `def test_...` statements with the same name bind the same module
global. The later definition replaces the earlier before pytest collects the
module, so collection can pass while silently omitting the earlier body. This
occurred in the Board VM Python tests: two identical smoke test definitions
looked like two tests in the file, but only one was collected.

When a duplicate test name is found, compare the complete bodies. Remove an
AST-identical duplicate while preserving the remaining assertions. If the
bodies have different assertions or comments, merge the unique checks into one
test or give the independent tests distinct descriptive names. Confirm the
actual count with `pytest --collect-only`; do not rename identical tests just
to inflate collection.
