---
category: Cross-platform & Windows BUILD_windows
---

# A Windows Python BUILD needs every first-party source root on PYTHONPATH

The task package's Windows BUILD ran pytest from its venv but omitted the
package source roots from PYTHONPATH. Four test modules then failed collection:
Python could not import the task module, csv-parser, or test-bootstrap. Its
baseline dependent also needs sensor-gap-task and rank-statistics source roots.

Keep a Windows recipe with its own Python 3.12 venv and development tools. Set
a semicolon-separated relative PYTHONPATH on each cmd.exe test and lint command,
including every first-party source directory used by that package. Keep the
pytest branch-coverage threshold and Ruff checks aligned with Linux.
