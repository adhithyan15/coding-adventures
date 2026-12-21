# Changelog

## Unreleased

- Support legacy empty PING and exact four-byte nonce echo; reject other admitted PING lengths with the existing program-independent InvalidFrame response and no state or HAL change.

- Add `BoardVmDevice::stop_and_reset()` for hosted owners. It clears the
  background cursor and delegates fallible runtime cleanup while retaining
  failed resources for an explicit retry.

- Add an opt-in device and stream-endpoint admission path that can refuse
  validated requests before dispatch while preserving the existing default
  entry points and error enums. Valid RUN payloads are decoded once and the
  same `RunRequest` is passed through admission and dispatch.
- Propagate failed runtime cleanup through STOP, RESET_VM, reset-before-run,
  program replacement, and reboot; never report STOPPED or acknowledge reboot
  while owned resources remain quarantined.
- Make `serve_available()` poll `try_read_byte()` across partial frames, dispatch at most
  one frame per call, and resume buffered frames in `serve_one()`. The adapter must
  provide nonblocking reads and bounded writes/flushes for the full call to be bounded.
- Reject frames that exceed the configured wire capacity and discard their
  remaining bytes through the zero delimiter before accepting another frame.
- Handle zero-capacity wire buffers without indexing them.
- Reject uncorrelated, response-direction, and board-only message envelopes
  before command dispatch, without replying to them or mutating device state.
