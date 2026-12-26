- **`LeaseId` is zeroized on drop**: the inner hex string is now
  held under `Zeroizing<String>` so reaped IDs are scrubbed from
  the heap. IDs are bearer capabilities; without zeroization the
  freed allocation would still contain the 32-char hex form
  until reused by the allocator. `Debug` on `LeaseId` is
  redacted (matches `LeasePayload`) so a stray `dbg!` cannot
  externalise the bearer cap.

### Out of scope (future PRs)

