## [Unreleased] - grafts tests forge a DAG (#22524)

### Tests

- `test_grafts_cannot_hide_committed_changes` wrote one graft line, `base X`,
  where X's real parent is base. That made the two each other's ancestors, and
  git's date-ordered merge-base walk answered by which second each commit
  landed in. X now also gets base's own parent, so the history stays a DAG.
- The test asks git (`rev-list --parents`) whether the graft took. If it did
  not, the test fails unless `BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS=1`, which
  turns it into a skip.
- New `test_replace_refs_cannot_hide_committed_changes`: the same forgery
  with `git replace --graft`. Its negative control always runs.
- The fixtures and negative controls unset the variables that redirect git
  (`GIT_GRAFT_FILE`, `GIT_NO_REPLACE_OBJECTS`, `GIT_DIR`, `GIT_SHALLOW_FILE`
  and the rest). The build tool's own entry points run without them too.

