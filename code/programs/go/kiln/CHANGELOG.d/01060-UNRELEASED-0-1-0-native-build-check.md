# Native build check

- Added Linux/amd64 `kiln build --check` for one pinned static-tool BUILD
  target. Build outputs are transferred byte-for-byte to a fresh mandatory
  test workspace, and the command publishes a bounded receipt only after
  successful testing and cleanup.
- Added the static CLI and helper integration fixture to the required sandbox
  test set.
