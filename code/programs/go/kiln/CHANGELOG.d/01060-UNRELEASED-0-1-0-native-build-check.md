# Native build check

- Added Linux/amd64 `kiln build --check` for one pinned static-tool BUILD
  target. Build outputs are transferred byte-for-byte to a fresh mandatory
  test workspace, and the command publishes a bounded receipt only after
  successful testing and cleanup.
- Added the static CLI and helper integration fixture to the required sandbox
  test set.
- Bounded source inventory entry count, cumulative relative-path metadata, and
  path depth before filtering or execution. Native receipt publication now
  reports closed-stdout writes as `INTERNAL`, and uncertain initial staging
  directories are preserved with their run ID in the diagnostic.
