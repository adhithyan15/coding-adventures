---
category: Cross-platform & Windows BUILD_windows
---

# Go filepath.Rel rejects synthetic packages on another Windows volume

A Windows build-tool test failed while computing repository-relative paths for
synthetic Rust packages. The checkout was on `D:` while `t.TempDir()` placed
the packages under `C:`; Go's `filepath.Rel` rejects paths on different
volumes. The same test passed on Linux because its paths shared one filesystem
root.

The fix is test-local: create synthetic package roots with
`os.MkdirTemp(checkout, ...)` and remove them during cleanup. This keeps fake
packages on the checkout's volume and preserves the production path check.

When a test passes repository paths to `filepath.Rel`, keep its synthetic
repository entries under the actual checkout. A system temp directory can be
on another Windows volume even when both paths exist and are readable.
