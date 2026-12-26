---
category: Testing & coverage
---

# Exported report ledgers need checks without emission

What went wrong: an exported report's trusted counter set required observed
outcome categories that the live loop tracked but did not add to its fragment.
The verifier correctly rejected the fragment, while the ordinary test path had
not checked its completed report unless file emission was enabled.

The fix increments each category where the independent outcome is observed and
asserts the completed report snapshot against live rejection totals and row
counts before optional emission. Keep report construction shared between the
emitting and non-emitting paths, and test that snapshot at the loop boundary.
