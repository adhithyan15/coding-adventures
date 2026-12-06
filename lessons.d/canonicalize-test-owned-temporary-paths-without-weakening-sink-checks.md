---
category: Testing & coverage
---

# Canonicalize test-owned temporary paths without weakening sink checks

On macOS, `TemporaryDirectory()` can return a path under `/var` while that path
resolves through a platform symlink to `/private/var`. A WAV sink that rejects
symlinked ancestors correctly refuses that uncanonicalized test path, so a
test asserting a successful write failed before checking the bytes.

Resolve each test-owned temporary directory before adding paths beneath it.
Python fixtures can use `Path.resolve(strict=True)`; Go fixtures can use
`filepath.EvalSymlinks`. macOS may spell a temporary path under `/var` while it
resolves through a platform alias under `/private/var` (including
`/var/folders` versus `/private/var/folders`).

Keep production path checks and direct symlink rejection tests unchanged.
Normalize only a directory the test created and owns, then construct intentional
negative symlinks below that physical root. Never normalize a caller-supplied
path at the sink boundary.
