---
category: Testing & coverage
---

# Check each bus read of a calibration or config block for blankness, not only the assembled whole

The BME280 keeps its calibration in two register ranges read by two separate
transfers. The blank check ran over the decoded whole, so a good first range
with an all-zero second one passed, and every later humidity was 0 with no
error. A part that loses power between the two reads produces exactly that:
during start-up it answers zeros.

The known-answer vectors and the reference oracle could not show it, because
both take already decoded values. A fault matrix did: one fault of each kind
at every transaction index, asserting that the user sees either the healthy
number or a typed error, never a different number.

What to do differently:
- Check every transfer of a multi-read block on its own, before decoding.
- For any driver, run the fault-at-every-transaction matrix and compare the
  values with a healthy run, not only that something was returned.
