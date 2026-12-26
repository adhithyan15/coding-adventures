---
category: Repo policy / workflow reminders
---

# Under CI contention, warehouse work on PR-less branches and keep stacking; don't wait on CI

On 2026-12-26 a session had four finished branches while the repository's
queued-run count stayed above the owner's limit. For about six hours it only
re-armed an hourly gate check: no new work started, and the branches were never
merged together to see whether they conflicted. When they finally were, one real
conflict appeared within minutes. The owner had to point out, again, that CI
must not block work.

A closed gate blocks releasing a PR, not working or pushing. Push each commit to
a branch with no PR after a secret scan (no workflow runs, and it survives the
container), stack the next piece on top, run `/security-review` before release,
and schedule one later gate check in the same turn. Procedure:
[CI-S19](../code/specs/CI-S19-warehouse-pattern.md).
