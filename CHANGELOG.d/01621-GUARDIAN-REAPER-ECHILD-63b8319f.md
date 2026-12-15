### Changed

- Guardian cleanup now waits for actual `ECHILD` within its absolute deadline;
  a `(0, 0)` poll receives bounded residual backoff, and nonfinite or
  nonpositive cleanup bounds are rejected before cgroup open or other side
  effects with the existing `CLEANUP_BOUND_INVALID` status.
- Preserved scoped validation: the 25 selected provenance tests, direct
  owned-child probe, and strict changed-file lint remain evidence-only and
  separate from whole-gate resource failures.
- No Warrant provider, real-export producer, or qualification claim is added.
