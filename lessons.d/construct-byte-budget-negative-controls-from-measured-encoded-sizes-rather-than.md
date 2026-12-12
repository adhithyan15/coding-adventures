---
category: Testing & coverage
---

# Construct byte-budget negative controls from measured encoded sizes rather than guessed row counts

The first native-capture combined-receipt negative control guessed that 500
sources and 256 long output names would exceed the limit. The independently
encoded template still fit, so the expected refusal failed even though the
production counter was correct.

Construct exact-limit and one-byte-over cases from independently measured
encoded sizes. For a combined-receipt control, also prove that its standalone
snapshot fits; otherwise an earlier snapshot refusal can mask a broken
receipt-budget check. Keep count limits and encoded-byte limits separate.
