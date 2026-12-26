### build-plan-sharding spec: PRs no longer have per-change macOS legs

The full-build section of `code/specs/build-plan-sharding.md` said pull requests keep their per-change macOS and Windows legs. That has been stale since #22552. Per-change macOS jobs now run only in the daily cross-OS full build, and PRs get a macOS leg only when the macOS-only suites gate selects it. PRs still keep their Windows legs. The adaptive PR pilot section now says the same thing. This is a documentation-only change; the CI workflow is unchanged.
