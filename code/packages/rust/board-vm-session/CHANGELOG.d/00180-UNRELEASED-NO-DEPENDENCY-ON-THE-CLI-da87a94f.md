## Unreleased: no dependency on the cli

### Changed

- No dependency on `board-vm-cli` (#24260). The `sim://` link is now
  `sim_link` here, `DEFAULT_HOST_NONCE` is here, and `session::start` runs a
  session over any connector.
- The `board-vm-session` program and its argument handling moved to the
  `board-vm-cli` package; `board_vm_session::start` is gone.
