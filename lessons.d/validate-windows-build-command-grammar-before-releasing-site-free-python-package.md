---
category: Cross-platform & Windows BUILD_windows
---

# Validate Windows BUILD command grammar before releasing site-free Python packages

The medical contract packages passed Linux site-free tests, but all three PRs
failed CI detect before tests because BUILD_windows contained a PowerShell
`$env:PYTHONPATH` assignment. The runner executes each line under `cmd /C`;
separate assignments would not persist either. Use one cmd-compatible line:
`set PYTHONPATH=src&& python -S -m unittest discover -s tests -v`.

Run the repository build-tool's `-validate-build-files` path before release.
A Linux suite, a Ruff pass or a security review does not exercise Windows
command grammar. Keep real hosted Windows execution separate from static
validation evidence. The root-cause and merge closure are tracked in #23856.
