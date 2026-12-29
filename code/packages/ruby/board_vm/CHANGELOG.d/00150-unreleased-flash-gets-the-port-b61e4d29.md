### Fixed

- `flash!` and Pico port rediscovery close a transport the connection built, so
  the upload tool gets the port and the next call opens the current one.
  `serial_transport:` injects the serial constructor.
- The request id checked in a reply is the one the native call used
  (`Native::Session#last_request_id`).
