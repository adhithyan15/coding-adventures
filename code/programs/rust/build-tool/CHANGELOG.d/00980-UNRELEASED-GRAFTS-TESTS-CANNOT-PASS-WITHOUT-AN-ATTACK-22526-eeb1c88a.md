## Unreleased - grafts tests cannot pass without an attack (#22526)

Test-only; no production code changed.

- The fixtures and negative controls remove the variables that redirect git
  (`GIT_GRAFT_FILE`, `GIT_NO_REPLACE_OBJECTS`, `GIT_REPLACE_REF_BASE`,
  `GIT_DIR`, `GIT_COMMON_DIR`, `GIT_OBJECT_DIRECTORY`,
  `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_INDEX_FILE`, `GIT_WORK_TREE`,
  `GIT_SHALLOW_FILE`) from their environment. An inherited `GIT_GRAFT_FILE` disarmed the graft,
  and the grafts tests then passed with no negative control.
- The CLI under test starts without them too, and the unit forgery tests
  require `GIT_GRAFT_FILE`, `GIT_NO_REPLACE_OBJECTS` and `GIT_REPLACE_REF_BASE`
  to be unset, so an
  inherited value cannot stand in for a missing defence.
- A graft that git did not apply is now a failure, not a warning.
  `BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS=1` opts out for a git without grafts.
- The unit test requires its `rev-list --parents` probe to succeed.
- New `replace_refs_cannot_hide_committed_changes`: the unit-level twin with
  `git replace --graft`, whose negative control always runs.

