---
category: Repo policy / workflow reminders
---

# Sparse checkout settings must be verified in the worktree configuration before checkout

A newly created `--no-checkout` worktree inherited an explicit
`core.sparseCheckout=false` in `config.worktree`. Writing `true` with ordinary
`git config` changed the shared configuration, but the worktree override still
won. Consequently `git read-tree -mu HEAD` attempted the full checkout despite
an accurately measured 5,821-file sparse plan. It exhausted free inodes after
materializing 231,471 reproducible baseline files. This was a setup failure,
not a failing source test or a training-memory limitation.

### Verify the effective setting before any checkout

When `extensions.worktreeConfig` is enabled, set the new worktree's settings
with `git config --worktree core.sparseCheckout true` and
`git config --worktree core.sparseCheckoutCone false`. Inspect
`git config --show-origin --get-regexp 'core.sparse|extensions.worktree'` and
assert the effective boolean is true before initializing its empty index.
Install measured anchored patterns first. Never guess a previous shared
configuration value or modify unrelated worktree overrides.

A bounded allocation watchdog should monitor free inodes during the owned
checkout and terminate only that owned subprocess before the reserve floor.
Afterward verify selected physical paths and Git blob identities against the
measured plan, index tree equality and a clean status. An unexpected expansion
must stop setup rather than trigger an automatic retry.

### Recovery preserves evidence and unrelated work

With coordinator approval, inventory every file in the failed new checkout
against the exact remote-retained baseline before removing any regenerated
bytes. Unknown or modified files stop recovery. Preserve `.git`, all commits,
warehouse evidence and other worktrees. Record the incident, missing raw logs,
actual resource recovery and corrected bootstrap separately from semantic
regression evidence. This incident's full inventory and receipt are retained
in the private warehouse; no implementation or local-only commit was removed.
