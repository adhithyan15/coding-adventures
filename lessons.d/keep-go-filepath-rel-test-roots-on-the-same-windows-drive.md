---
category: Cross-platform & Windows BUILD_windows
---

# Keep Go filepath.Rel test roots on the same Windows drive

Windows CI can fail before exercising the behavior under test when a Go test
passes a checkout path on one drive and a `t.TempDir()` path on another to
`filepath.Rel`. On Windows, those paths are incomparable and `filepath.Rel`
returns an error. This affected the historical web-vector selection/hash and
kiln-input tests, which combined a checkout on `D:` with temporary files on
`C:`. Keep both roots on one drive, or make cross-drive behavior an explicit
test case that expects the error. A different-drive `filepath.Rel` error is
not evidence of a failure in unrelated code tested by the same job.
