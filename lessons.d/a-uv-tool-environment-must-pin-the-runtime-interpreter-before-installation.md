---
category: Python
---

# A uv tool environment must pin the runtime interpreter before installation

`uv tool run` selected Python 3.13 for a build-tool preflight when the package
required the pinned 3.12 runtime. The created target was kept as a failed
preflight and was not used. Re-running with `uv tool install --python
/opt/codex/runtimes/codex-primary-runtime/dependencies/python/bin/python3.12`
selected the intended interpreter and installed the small pytest/coverage
tool set.

For repository checks, pass the exact runtime interpreter to `uv` before tool
installation, verify `python --version` and the executable path, and preserve
any mismatched environment as a failed setup record instead of treating it as
test evidence.
