---
category: Repo policy / workflow reminders
---

# A script with an unset log-directory variable writes to the filesystem root: use set -u and absolute scratch paths

**What went wrong.** An agent's verification script wrote its logs as `"$LOGDIR/name.log"` with
`LOGDIR` unset. The shell expanded it to `/name.log`, so the logs landed in the filesystem root,
outside the worktree and the session scratchpad, and nothing failed.

**Fix.** Put `set -u` at the top of the script and give log paths as absolute paths under the
session scratchpad.

**Do differently.** An unset variable is an empty string, not an error, unless you ask. Every
script that builds a path from a variable starts with `set -u`, and checks that the directory
exists before writing to it.
