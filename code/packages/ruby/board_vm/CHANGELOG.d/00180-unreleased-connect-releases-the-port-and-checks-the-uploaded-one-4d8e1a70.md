### Fixed

- A `connect` whose `flash:` or `smoke:` step raises now closes the port it
  opened.  A transport passed in stays open.
- The port an upload tool reports is adopted only when it is a serial port
  path device discovery could list; anything else raises `TransportError`.

### Added

- `Session#reset_vm`.
- `Connection.new(windows:)`, which platform's port paths are accepted.
