---
category: Python
---

# Load sibling Python test helpers from the script directory in isolated unittest discovery

When a Python CLI imports a helper located beside the CLI, unittest discovery
from a different working directory does not automatically put that script
directory on `sys.path`. Add the resolved script directory explicitly in the
test before importing the CLI module, so tests behave the same under discovery
and direct invocation. Derive repository paths from the script's directory
layout and assert the resolved target exists; `parents[n]` counts from the
file's directory and is easy to miscount in nested scripts. When validating a
BUILD line, run it from the package directory with the same relative script
path; do not mix a package-relative path with a repository-root working
directory.
