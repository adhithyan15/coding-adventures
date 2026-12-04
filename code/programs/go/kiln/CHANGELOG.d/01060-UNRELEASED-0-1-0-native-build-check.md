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
- Pin checkout/control and mutable tool leaves with O_PATH before regular-type,
  expected-snapshot and byte admission. Reopen only the held regular inode via
  trusted current-process procfs; keep control absence distinct from later
  failures. Ignore revalidation performs metadata-only pinning. (#20894)
- Refuse non-Linux/amd64 runtime targets, including Android's Go linux-tag alias,
  before native build flag parsing or input/tool I/O; preserve planning and the
  existing SANDBOX diagnostic/status. (#20896)
