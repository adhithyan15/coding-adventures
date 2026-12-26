## Unreleased — nesting is bounded

### Added

- `MAX_NESTING_DEPTH` (256) and `NestingTooDeepError`. `dispatch()` counts
  how deep it is and refuses past the limit, so a scene nested a hundred
  thousand levels deep, or one that contains itself, is refused instead of
  overflowing the stack. The count is restored even when a handler throws,
  so a refused scene does not affect the next render. `deepEqual()` (used by
  `patch()`) is bounded the same way. Found by the REPO01 1b fuzzing.

### Verified

- Property and fuzz tests (`tests/properties.test.ts`, seeded):
  - `execute()` visits every instruction in painter's order over 2,000
    generated scenes, refusing only unknown kinds;
  - the nesting limit is exact (256 levels draw, 257 refuse);
  - a refusal leaves the VM usable;
  - `patch()` reports exactly the vanished ids as deletions and the new tail
    as insertions over 2,000 pairs, and nothing for an unchanged scene with
    distinct ids.
- A quirk is pinned rather than changed: with a repeated id, `patch()` can
  report an update for an unchanged scene, because it keeps only the last
  instruction with each id.

