---
category: Cross-platform & Windows BUILD_windows
---

# Windows synthetic package fixtures must share a volume with their repository root

The historical-web graph tests passed on Linux but failed on Windows when the
checkout and a package root created with `testing.T.TempDir()` lived on
different drives. `filepath.Rel` correctly returns an error across volumes, so
the graph builder rejected those fixture paths.

Put the graph root and every synthetic package under the same `t.TempDir()`
directory. Do not mix package paths rooted in the checkout with paths rooted in
an ordinary temp directory. This isolates the fixture from the checkout and
keeps production path validation strict on every platform.
