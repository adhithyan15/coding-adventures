### Changed

- This package builds the `board-vm-session` program, with `session_start`
  for its arguments (#24260).
- The `sim://` link moved to `board_vm_session::sim_link`; this crate no
  longer exports `SimLink`, `SimTransport`, `is_sim_endpoint` or
  `DEFAULT_HOST_NONCE`.
