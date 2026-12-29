---
category: Repo policy / workflow reminders
---

# Standalone build files must declare local package prerequisites

When a package `BUILD` uses another first-party package, its `build-tool: deps`
metadata must list that package even if `PYTHONPATH` names the dependency's
source directory. The source path lets the command import the package; the
dependency declaration lets the build planner build the package first and
validate the target on its own. Keep both in sync with the package's actual
commands and direct imports.
