## Unreleased — Bound the continued-entry resolver fixture

- The 1 MiB continued dependency-entry regression now uses a temporary
  repository marker to bound repository discovery and checks the exact existing
  line/byte-cap refusal from the full five-package resolver. The one-second
  limit and production resolver behavior are unchanged.
