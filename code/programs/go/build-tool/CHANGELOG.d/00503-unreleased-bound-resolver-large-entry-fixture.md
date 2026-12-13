## Unreleased — Bound the continued-entry resolver fixture

- The 1 MiB continued dependency-entry regression now uses a temporary
  repository marker to bound repository discovery and checks the exact existing
  subject-manifest path and line/byte-cap refusal from the full five-package
  resolver. Setup and resolver timings are logged separately; the one-second
  full-resolution limit and production resolver behavior are unchanged.
