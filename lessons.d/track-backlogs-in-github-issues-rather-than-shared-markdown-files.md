---
category: Repo policy / workflow reminders
---

# Track backlogs in GitHub Issues rather than shared markdown files

Concurrent PRs repeatedly collided on shared markdown backlog files such as
`code/specs/VOS-BACKLOG.md` (six open VOS PRs blocked simultaneously on
row-level merge conflicts in the same table). This is the same append-hotspot
failure mode that forced `lessons.md` and `CHANGELOG.md` to be sharded into
`lessons.d/` and `CHANGELOG.d/`, except mutable task status does not belong in
git history at all.

### What to do instead

- **Use GitHub Issues for all new backlog items and task status updates**
  (`gh issue list`, `gh issue view`, `gh issue create`, `gh issue edit`). Link
  PRs with `Closes #<issue>` so items close automatically on merge without
  touching any shared file.
- **Do not create new `*-BACKLOG.md` files** or append new tracking tables to
  existing ones. Keep `code/specs/` focused on stable design specifications.
- **Migrating existing backlog files:** Once in-flight PRs touching an existing
  `*-BACKLOG.md` file have merged, migrate its open items to GitHub Issues
  (with area and priority labels) and replace the markdown file with a short
  pointer stub linking to the corresponding GitHub Issue/label so agents looking
  for the old path are redirected immediately.
