# Changelog

## Unreleased

- Make `serve_available()` poll `try_read_byte()` across partial frames, dispatch at most
  one frame per call, and resume buffered frames in `serve_one()`. The adapter must
  provide nonblocking reads and bounded writes/flushes for the full call to be bounded.
- Reject frames that exceed the configured wire capacity and discard their
  remaining bytes through the zero delimiter before accepting another frame.
- Handle zero-capacity wire buffers without indexing them.
- Reject uncorrelated, response-direction, and board-only message envelopes
  before command dispatch, without replying to them or mutating device state.
