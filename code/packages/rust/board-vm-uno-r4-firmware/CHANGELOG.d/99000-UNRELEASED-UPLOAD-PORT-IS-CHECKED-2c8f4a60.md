### Changed

- The port Arduino CLI reports after an upload is opened only if it passes
  `board_vm_host::port_path`; otherwise the port already given is kept.
  `parse_new_upload_port` and `smoke_port_after_upload_output` take the
  platform.
