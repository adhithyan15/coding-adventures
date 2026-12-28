---
category: Testing & coverage
---

# A test that pins another crate's error text breaks main when that crate changes in a parallel PR

Two PRs merged on the same day, each green on its own, and together they
turned `mosaic-package-resolver` red on main:

- #22770 added `build_stores_a_bounded_manifest_error`, which writes a
  200,000-byte manifest line and asserted that the stored error carried the
  resolver's own truncation marker, `… (N bytes omitted)`.
- #22961 changed `mosaic-package-manifest` so its own syntax error quotes only
  an excerpt. The error stayed bounded, but now short enough that the
  resolver's cut never fired, so the marker was gone.

Neither PR's CI ran the other's change: each was built before the other merged.

Fix: the test now asserts what a caller relies on: the stored error is within
`MAX_ERROR_DETAIL_BYTES` and names the syntax error. The resolver's own cut
keeps its direct unit tests, in `src/lib.rs` and `tests/error_bounds.rs`.

Do differently:
- When a test crosses a crate boundary, assert the guarantee the consumer
  promises (a bound, a refusal, a kind), not the exact text or the marker of
  the layer that happens to supply it today. Test each layer's own mechanism
  in that layer, with an input that reaches it.
- Before merging main into a branch, or replaying it onto main, run the tests
  of every crate the other merged PRs touched, not only your own. The pair is
  what is new.
