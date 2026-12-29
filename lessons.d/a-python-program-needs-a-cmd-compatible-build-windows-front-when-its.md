---
category: Cross-platform & Windows BUILD_windows
---

# A Python program needs a cmd-compatible BUILD_windows front when its BUILD runs POSIX-only syntax

The sensor-gap CPU comparison had a Linux `BUILD` with `.venv/bin/python` and
`PYTHONPATH="..."` assignments, but no `BUILD_windows`. The build system runs
that generic BUILD under `cmd.exe` on Windows. The Windows build-front audit
correctly reported each POSIX-only command as a blocking fallback finding.

Add a package-owned `BUILD_windows` using Windows venv paths such as
`.venv\Scripts\python.exe`, semicolon-separated `PYTHONPATH` entries and
`set "PYTHONPATH=..."&& command` so the environment assignment applies to that
command in `cmd.exe`. Keep dependency installation, test runner, coverage
threshold and lint checks aligned with the Linux BUILD. A generic BUILD is not
portable merely because its Python source is platform-neutral.
