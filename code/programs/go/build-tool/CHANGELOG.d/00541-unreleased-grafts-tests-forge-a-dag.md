## Unreleased

### Tests

- `TestGraftsCannotHideCommittedChanges` (internal/gitdiff) forges a DAG
  (#22524). Its one graft line, `base X`, where X's real parent is base,
  made the two each other's ancestors, and git's date-ordered merge-base
  walk then answered by which second each commit landed in. This was read
  as macOS git ignoring grafts (#22505). X now also gets base's own parent.
- The test asks git (`rev-list --parents`) whether the graft took. If it
  did not, the test fails unless `BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS=1`,
  which turns it into a SKIP. It used to SKIP by itself.
- New `TestReplaceRefsCannotHideCommittedChanges`: the same forgery with
  `git replace --graft`. Its negative control always runs.
- The fixtures and negative controls remove the variables that redirect git
  (`GIT_GRAFT_FILE`, `GIT_NO_REPLACE_OBJECTS`, `GIT_DIR` and the rest)
  from the environment they inherit, `GIT_SHALLOW_FILE` included. The
  build tool's own entry points run without them too.
- With `GIT_GRAFT_FILE` or `GIT_NO_REPLACE_OBJECTS` removed from both
  hardened environments, the matching test fails (checked by hand).
