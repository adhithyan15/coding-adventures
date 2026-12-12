### Changed

- **Backlogs and task tracking now live in GitHub Issues, not markdown backlog
  files.** Agents and contributors should look at GitHub Issues (`gh issue
  list`, filtered by area/priority labels) rather than reading or editing
  shared `*-BACKLOG.md` files, and link PRs with `Closes #<issue>` instead of
  updating in-repo backlog tables. Shared markdown backlogs (such as
  `code/specs/VOS-BACKLOG.md`) caused concurrent PRs to collide on the same
  table rows and block CI/merge. Added the rule to `CLAUDE.md` and recorded the
  lesson in
  `lessons.d/track-backlogs-in-github-issues-rather-than-shared-markdown-files.md`.
  Existing `*-BACKLOG.md` files will be migrated to GitHub Issues and replaced
  with short pointer stubs linking to their GitHub Issue/label once in-flight
  PRs touching them have merged.
