## [Unreleased] - rule examples assign targets to _targets (#24229)

### Fixed

- The examples in the rule files and the README show `_targets = [py_library(...)]`
  where they showed a bare call. A rule returns its target and does not
  register it, so a BUILD with no targets fails with `STARLARK_NO_TARGETS`.
  The examples also `load()` by repository path, not `//rules:`. Comments
  and docs only.

