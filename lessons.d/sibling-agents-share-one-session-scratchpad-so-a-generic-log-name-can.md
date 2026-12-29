---
category: Testing & coverage
---

# Sibling agents share one session scratchpad, so a generic log name can hold another run's output

While building BVM25 work item 3, a coverage log written as
`$SCRATCHPAD/cov.log` was read back holding the compile output of a different
worktree: another agent of the same session had written the same name. The
scratchpad is per session, not per agent, so a grep of a shared log name can
report another branch's test result as your own.

Make a directory named for your branch inside the scratchpad and write every
log, target directory and runner script there. Before quoting a result, check
the log names your worktree's path, or print the exit status and counts
directly from the command that ran.
