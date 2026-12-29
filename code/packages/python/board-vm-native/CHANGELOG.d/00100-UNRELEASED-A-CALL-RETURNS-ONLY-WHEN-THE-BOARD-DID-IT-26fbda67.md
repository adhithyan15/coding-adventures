## Unreleased: a call returns only when the board did it

### Changed

- Every `Session` call raises unless the board did what was asked (#24272):
  `BoardError` for a refusal or a faulted run, `ProtocolError` for no reply or
  a reply that is not to the request. A call of several steps stops at the
  first, so a refused upload is never followed by a run.
- A session with no transport raises `TransportError` instead of building
  frames; serial connections need a transport. Write-only transports are
  refused.
- Transport errors (`SerialTransportError`, `SimTransportError`,
  `FrameTooLargeError`, `UnsupportedTimeoutError`) are now `TransportError`.

### Added

- `FrameBuilder`, to build the frames of a call without a board.
- `TransportError` and `ProtocolError`, as in the Ruby SDK.

### Removed

- `ProtocolResult.refused` and `SessionResult.raise_for_errors()`: a result
  is never a refusal now.
