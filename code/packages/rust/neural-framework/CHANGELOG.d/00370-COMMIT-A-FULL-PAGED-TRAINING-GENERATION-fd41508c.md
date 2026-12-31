## [Unreleased] — Commit a full paged training generation

Add a V2 paged-state mode that reads from the previous generation and
publishes one cursor after every weight and optimizer page succeeds.
