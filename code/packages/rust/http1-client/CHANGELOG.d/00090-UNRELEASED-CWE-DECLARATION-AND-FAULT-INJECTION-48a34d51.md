## CWE declaration, exploit tests and fault injection

### Changed (breaking)

- Bare CR or LF, folded header lines and white space before a colon are
  refused (`InvalidHeaderLine`). Servers that end lines with LF alone no
  longer work.
- `Transfer-Encoding` with `Content-Length` is refused, and so is a coding
  other than `chunked` on a read-to-end body
  (`UnsupportedTransferCoding`).
- New variants `InvalidHeaderLine`, `UnsupportedTransferCoding` and
  `OutOfMemory`.

### Fixed

- A folded line was read as a header of its own, so it could set the length.
- Parse errors quoted server bytes.
- A clock that stepped back returned time to the deadline.
- The response buffer is grown fallibly.

### Added

- `code/specs/http1-client.hardening.json` with an exploit test per class,
  no-panic and numeric lints, `forbid(unsafe_code)`, and fault injection:
  every call, seeded schedules, lies and a jittering clock.
