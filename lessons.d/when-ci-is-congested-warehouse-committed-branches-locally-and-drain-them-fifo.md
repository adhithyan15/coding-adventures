---
category: CI & GitHub Actions
---

# When CI is congested, warehouse committed branches locally and drain them FIFO once open PRs drop below 50

On 2026-12-26 the free-plan CI queue held about 60 queued and 110 pending runs
with only 2 to 4 in progress, and some PR runs waited more than five hours.
Every extra push deepened the queue or restarted a PR's CI.

When 50 or more PRs are open, or CI will not start new jobs: commit work on
named branches in their own worktrees, stack on them as needed, and open no new
PRs. Do push each reviewed branch to origin: a push to a non-main branch started
no workflow (re-check before relying on it), it survives the container being
reclaimed, and it lets a clean worktree be removed to free disk. Once fewer than
50 PRs are open, open PRs for the oldest base first, then the rest in the order
they became ready, refreshing each against `origin/main` just before. Never
kick CI with re-runs, empty commits or close-and-reopen.

The full rules, commands and poller script are in
[CI-S18](../code/specs/CI-S18-warehouse-pattern.md).
