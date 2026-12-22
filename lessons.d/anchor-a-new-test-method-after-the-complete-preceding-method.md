---
category: Testing & coverage
---

# Anchor a new test method after the complete preceding method

A patch inserted a new test after a matching refusal line in the middle of the
old method. Two trailing cases became part of the new method. Both tests still
passed because the assertions ran, but the promised unchanged old method was
no longer identical. Reading the complete diff caught the misplaced boundary.

Anchor additions against the next method or end-of-class boundary after reading
the whole preceding method. Restore its complete body and compare untouched
methods structurally before claiming assertion preservation. A green suite does
not establish that a narrow migration kept every unrelated method unchanged.
