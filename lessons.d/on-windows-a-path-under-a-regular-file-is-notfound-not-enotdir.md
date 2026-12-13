---
category: Cross-platform & Windows BUILD_windows
---

# On Windows a path under a regular file is NotFound, not ENOTDIR, so NotFound alone cannot mean absent

**What went wrong.** `ingot4-golden`'s `DirStore::read` mapped `ErrorKind::NotFound` from
`symlink_metadata(root/name)` to `Ok(None)`, meaning "fixture absent". A hostile test replaces
the data directory with a regular file and expects an `Io` error. On Linux the lookup fails with
ENOTDIR (`ErrorKind::NotADirectory`), so the test passed locally. On Windows the same lookup
gives ERROR_PATH_NOT_FOUND, which std maps to `NotFound`, so the read returned `Ok(None)` and the
test failed only on the windows-2025 build (#21111).

**The fix.** Treat `NotFound` as "absent" only while the store root is still a directory
(`self.root.is_dir()`); otherwise return an I/O error. A second test removes the root
directory outright. That path returns `NotFound` on every OS, so the logic is exercised on
Linux as well.

**What to do differently.** Whenever code turns `NotFound` into "missing, which is fine",
ask what happens if the parent itself is gone or is a file, and check the parent explicitly.
Don't rely on ENOTDIR: Windows never produces it for this case.
