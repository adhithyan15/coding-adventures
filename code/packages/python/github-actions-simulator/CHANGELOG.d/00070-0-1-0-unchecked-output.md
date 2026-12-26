### Fixed

- A workflow whose job could publish output that `check-dist` never saw is
  unresolved: a wider upload path, a script after the check, a second app, or
  publishing something other than `dist` or a download. `Proof.note` now states
  what a proof assumes.
