---
category: Cross-platform & Windows BUILD_windows
---

# A platform panic hook can dominate a measured unwind window

A generated Rust harness may install a no-op panic hook before invoking an
export, while a direct test call to `Suite::run_recorded` inherits the process
hook. The default hook formats and prints the panic during unwinding, inside the
measured allocation window. On Windows this produced a 10,448-byte peak for a
subject panic against a 128-byte fixture bound.

Use the same no-op hook around direct evidence execution and restore the prior
hook before assertions. Keep an allocating-hook negative control in an isolated
child process so the measured allocation mechanism remains exercised and the
real bound stays fixed. The panic payload remains part of the measured export.
