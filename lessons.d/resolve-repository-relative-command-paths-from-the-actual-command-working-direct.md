---
category: Repo policy / workflow reminders
---

# Resolve repository-relative command paths from the actual command working directory

The synthetic-reader implementation used the medical application directory as
the working directory for module commands, then accidentally reused paths
relative to the repository root in Ruff and git-add commands. Those checks
failed to find files; a subsequent independent generation command still ran.
No code was lost, and the commands were rerun from the correct directory.

Use repository-root paths only with an explicit repository-root working
directory. Use local module paths when running inside an application. Start
dependent mutation sequences with `set -e` so a failed staging operation does
not fall through into a misleading commit attempt. Inspect each command result
rather than treating the final shell exit status as proof that earlier checks
ran successfully.
