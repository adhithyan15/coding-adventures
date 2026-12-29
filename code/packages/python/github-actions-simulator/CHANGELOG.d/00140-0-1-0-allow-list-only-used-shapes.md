### Changed

- The proof allow-list now holds only `if:` texts that a modelled workflow
  uses. Removed: `success()`, `failure()`, `always()`, `cancelled()`,
  `!cancelled()`, `false`, the numeric `github.run_attempt != 1`, and the
  `github.event_name` shapes other than
  `!= 'pull_request' && github.ref == 'refs/heads/main'`. A workflow using one
  is now `unresolved` in proofs; simulation still evaluates it.
- The encoder no longer models status functions, and the unreachable
  "cancellation of parallel jobs is not encoded" answer is gone.

### Fixed

- A job gated on `github.run_attempt != '1'` is again left out of a
  first-attempt proof (the check looked only for the numeric form).
