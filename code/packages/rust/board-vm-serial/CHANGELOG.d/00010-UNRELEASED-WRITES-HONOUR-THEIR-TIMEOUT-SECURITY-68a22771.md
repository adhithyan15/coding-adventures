## Unreleased — Writes honour their timeout (security)

- **Fixed a denial of service.** A board that stopped reading (or a USB-CDC device that only NAKed) could block a writer forever: on Unix `serialport` polls with a timeout and then issues one *blocking* `write(2)`, which waits for the whole buffer once any room is free. `flush` (`tcdrain`) was unbounded too.
- `BoardSerialTransport::open` now returns ports whose descriptor is non-blocking on Unix, and every `write`, `write_all`, `write_fmt`, `flush`, `read` and drop is bounded by the configured timeout. `write_all` has one deadline for the whole buffer; on expiry the `io::Error` (`TimedOut`) carries a `SerialWriteTimeout { written, total }`.
- `flush` waits for the driver's output queue to empty instead of calling `tcdrain`/`FlushFileBuffers`. Dropping a port whose queue will not drain discards the queue.
- The public signatures are unchanged.
