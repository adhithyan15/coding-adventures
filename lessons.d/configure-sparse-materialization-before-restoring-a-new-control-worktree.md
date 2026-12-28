---
category: Workspace & package metadata
---

# Configure sparse materialization before restoring a new control worktree

An initial control-worktree restore ignored the intended sparse selection and
materialized broad source. The incomplete new worktree was caught and recovered
before any build; existing qualified worktrees and reference inputs stayed
unchanged.

Configure the per-worktree sparse patterns and initialize its index first.
Use a guarded read-tree operation which honors those selected paths. Avoid a
broad restore or an ignore-skip-worktree-bits option as a shortcut. Verify the
expected materialized files and disk headroom before running any build, and
recover only the newly created incomplete worktree if setup fails.
