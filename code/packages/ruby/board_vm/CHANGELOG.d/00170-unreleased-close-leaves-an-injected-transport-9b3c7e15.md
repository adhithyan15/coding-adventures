### Changed

- `Connection#close` closes only a transport the connection built. One passed
  as `transport:` stays the caller's to close.
