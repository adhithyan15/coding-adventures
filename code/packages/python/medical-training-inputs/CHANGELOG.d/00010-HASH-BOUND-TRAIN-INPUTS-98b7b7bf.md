# 0.1.0 — Hash-bound TRAIN inputs

- Bind all accepted/repaired TRAIN bytes to an independently pinned frozen manifest.
- Reject corrupt payloads, count/split/id changes, overlapping or invalid UTF-8 spans,
  duplicate/nonfinite JSON and accidental heldout payload admission.
- Preserve immutable source bytes while returning independent decoded records.
- Keep numerical training, native effects and final model acceptance outside this slice.
