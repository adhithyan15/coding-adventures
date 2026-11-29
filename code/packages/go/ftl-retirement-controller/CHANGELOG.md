# Changelog

## Unreleased

- Add `CopyNextExcluding` for an additive caller-owned destination-block fence.
- Check external fences against an independent owner model over masks, cuts,
  active/incomplete device destinations, and retry outcomes.
- Add `ApplyFencedLoss` to apply an exact in-service owner-loss claim only
  while its block is draining, returning the block, logical and physical
  coordinates and its completed-erase count without changing the ledger fence.
- Add `Complete` to retire a block only after the current device page map
  confirms it has no live pages. Completion changes the immutable ledger but
  leaves physical bytes and erase metadata untouched, and retired blocks stay
  fenced after later physical erasure.
- Add `CopyNext` to join a draining retirement ledger to the current first
  readable copy in the NAND relocation device. Refuse mismatched block
  geometry before target lookup, preserve typed target and planning errors,
  and return the original device with a zero receipt on refusal.
- Check media cut results and retries against an independent byte-array model,
  including all-ones prefixes, multiple retiring neighbors, capacity,
  active/incomplete sources, and the maximum page width.
