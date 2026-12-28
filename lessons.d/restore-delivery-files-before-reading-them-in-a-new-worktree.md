---
category: Repo policy / workflow reminders
---

# Restore delivery files before reading them in a new worktree

The standalone extern preparation tried to read its registry shard from the
new main-based delivery worktree before restoring that warehouse-only file.
The read correctly failed because each worktree has its own checked-out
snapshot. Inspect an unrestored file with `git show <source>:<path>`, or restore
the explicitly selected paths first and read them afterward. Keep the source
revision and delivery checkout distinct when extracting bounded changes.

The subsequent broad VER35 run also found two import failures because shared
release-gate fixtures read ct-compare's assurance report outside those sparse
cones. Focused extern tests passed, but the broader suite and complete registry
guard remain pending until the full checkout is populated. Do not mask fixture
imports, stub absent packages or call sparse preparation complete validation.

The later full-checkout attempt exhausted all2,097,152filesystem inodes despite
6.6GiB of free bytes. Check `df -i` as well as byte capacity before creating
another large worktree. A trailing `git status` masked the checkout failure's
exit code; use `set -e` or inspect the mutation result before dependent checks.
Only18verified ignored/regenerable Python cache files were removed to make room
for Git's recovery, then sparse patterns were reapplied. The checkout was clean
and223,754inodes free afterward; broad tests/full registry remain pending until
merged-worktree cleanup provides enough file capacity. No guard was waived.

The final recovery rotated materialization: an older clean PR worktree had
already completed full local validation, so retaining its exact reviewed commit
with sparse cones released duplicate learning/document inodes while CI ran.
The new delivery's full checkout then completed cleanly. Broad checks run only
after full materialization; any new head on the older branch needs its relevant
full validation restored before another push. Worktree removal still waits for
verified merge and preserved remote history.

A later tiny no-checkout evidence editor populated its sparse artifact paths but
left tracked root AGENTS.md/CLAUDE.md absent. `git status` exposed those deletions
before staging. Restore the two exact tracked files from HEAD, then verify only
the intended documents/manifest/lesson are changed. Initializing an index alone
does not prove that every selected delivery file was materialized.
