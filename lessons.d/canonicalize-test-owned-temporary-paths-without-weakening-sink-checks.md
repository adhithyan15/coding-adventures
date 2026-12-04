---
category: Python
---

# Canonicalize test-owned temporary paths without weakening sink checks

On macOS, `TemporaryDirectory()` can return a path under `/var` while that path
resolves through a platform symlink to `/private/var`. A WAV sink that rejects
symlinked ancestors correctly refuses that uncanonicalized test path, so a
test asserting a successful write failed before checking the bytes.

Resolve the test-owned temporary directory with `Path.resolve(strict=True)`
before adding the output filename. Keep the sink's production path checks and
the direct symlink rejection tests unchanged: normalize only a directory the
test created and owns, never a caller-supplied output path.
