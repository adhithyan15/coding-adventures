---
category: Testing & coverage
---

# An encoder and decoder written together can share a bug that every round trip hides, so test each against an independent implementation

### What went wrong

The GIF encoder and decoder both widened LZW codes one entry early (#23224).
The errors cancelled, so every round-trip test passed, including downstream
ones built on `encode_gif`, while real GIFs failed to load and our output was
unreadable elsewhere. The spec pseudocode had the same mistake, so reading
the code against the spec found nothing.

### What to do

- Decode committed fixtures written by an independent encoder, and check the
  encoder's output with an independent decoder. Record how each was made.
- Derive the expected behaviour in the test from the published standard, in a
  different form from the implementation (here, a closed formula for the width
  against an incremental rule).
