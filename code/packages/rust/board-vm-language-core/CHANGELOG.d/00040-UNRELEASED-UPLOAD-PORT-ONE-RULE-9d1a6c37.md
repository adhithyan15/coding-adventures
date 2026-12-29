### Changed

- `arduino_cli_new_upload_port` and the upload handoff functions take the
  platform, and believe a reported port only by `board_vm_host::port_path`.
  That module replaces `is_serial_port_path` here.
