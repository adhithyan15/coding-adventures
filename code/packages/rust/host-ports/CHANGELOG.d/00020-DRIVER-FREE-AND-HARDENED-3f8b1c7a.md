### Changed

- No longer depends on `printer-probe` (and through it on printer drivers).
  `UsbFacts` is defined here, with `Interface`; `device_id` is now
  `DeviceIdBytes`. A caller that hands facts to a driver converts the fields.
- **Breaking:** `conformance::byte_link` takes a `Peer`, and moves real bytes
  both ways.
- The HTTP suite checks request headers (`/header`); the hardware suite
  requires both calls to succeed. Violation names carry their suite, and
  `conformance::RULES` lists them all.

### Fixed

- `FakeLink::fail_next(Disconnected | Closed)` left the link usable afterwards;
  it is now dead for good (DIO00 part B).
- A serial number in the USB device ID was printed by `Debug`.
- `Debug` of an `HttpRequest` printed `user:password@` from its URL.
- A suite could pass an adapter that dropped every write, or one whose facts
  always failed.

### Added

- One negative control per rule, properties HP-P1 to HP-P5 with mutants,
  hostile-input tests and a fuzz target over the port calls.
