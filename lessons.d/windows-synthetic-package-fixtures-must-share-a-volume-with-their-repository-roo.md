---
category: Cross-platform & Windows BUILD_windows
---

# Windows synthetic package fixtures must share a volume with their repository root

The historical-web graph tests passed on Linux but failed on Windows because
`testing.T.TempDir()` created synthetic package roots on `C:` while the checkout
and graph root were on `D:`. `filepath.Rel` correctly returns an error across
volumes, so the graph builder rejected those fixture paths.

Create the ordinary temporary directory first and keep it when
`filepath.Rel(repoRoot, tempDir)` succeeds. Only on a cross-volume error, create
a temporary directory under `repoRoot` with `os.MkdirTemp` and remove it with
`t.Cleanup`. This keeps source-tree files out of ordinary Linux/macOS test runs
and keeps production path validation strict.
