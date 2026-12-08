## Unreleased — Windows build-tool test budget

- Raise the `go/programs/build-tool` recipe timeout from 15m to 25m. The
  suite fits in ~2m on macOS and ~3.5m on Ubuntu but needs ~20m on
  windows-2025 (repository-wide discovery, trigger resolution, and plan
  subprocess tests), so the 15m budget from #20239 kills the run
  mid-suite with `panic: test timed out`. A package split for the
  slowest repository-wide tests follows separately.
