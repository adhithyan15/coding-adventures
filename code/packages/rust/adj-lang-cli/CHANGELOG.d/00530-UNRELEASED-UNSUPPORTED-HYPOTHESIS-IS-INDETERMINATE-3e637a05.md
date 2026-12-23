## [Unreleased] - an unsupported hypothesis is indeterminate

- A `? h` query that nothing supports now yields
  `"decision":{"type":"indeterminate",…,"reason":"no_support"}` instead of
  `determinate` at 0.5 (logic-engine change; ADJ14, "The decision").

