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
