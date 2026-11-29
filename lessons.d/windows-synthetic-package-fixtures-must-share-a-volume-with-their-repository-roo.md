---
category: Cross-platform & Windows BUILD_windows
---

# Windows synthetic package fixtures must share a volume with their repository root

The historical-web graph tests passed on Linux but failed on Windows because
`testing.T.TempDir()` created synthetic package roots on `C:` while the checkout
and graph root were on `D:`. `filepath.Rel` correctly returns an error across
volumes, so the graph builder rejected those fixture paths.

When a test passes synthetic package paths to a graph rooted at the repository,
create those temporary packages with `os.MkdirTemp(repoRoot, ...)` and remove
them with `t.Cleanup`. Keep the containment and relative-path checks intact;
make the fixture share the root's volume instead of weakening production path
validation.
