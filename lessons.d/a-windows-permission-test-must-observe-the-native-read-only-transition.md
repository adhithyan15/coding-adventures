---
category: Cross-platform & Windows BUILD_windows
---

# A Windows permission test must observe the native read-only transition

Go's os.Chmod permission bits do not map to distinct Unix modes on Windows:
a change from 0644 to 0600 may leave the reported FileInfo.Mode unchanged.
A test that checks only the resulting refusal can miss that its mutation never
happened.

Choose a native read-only transition, assert that the before and after
FileInfo metadata differ in the intended permission bits, and restore
writability before temporary-directory cleanup. For path inventories, compare
cwd-relative POSIX keys with Path.relative_to(cwd).as_posix() instead of
trimming a host-specific separator prefix; keep exact content digests and
ancestor refusals.
