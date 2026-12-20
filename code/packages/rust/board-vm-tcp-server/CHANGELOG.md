# Changelog

## Unreleased

- Update the admission literal-oracle test for the dual-profile PING endpoint work: a PING error frame now carries NO_PROGRAM_ID (0xFFFF) instead of the loaded program's id.
- Keep lifecycle EOF tests portable by using the bounded nonblocking-poll helper after socket shutdown; exact EOF reads remain asserted.

- Add an owned loopback-only TCP server that creates a fresh device per peer
  after socket setup and keeps fallible cleanup custody in place.
- Add explicit cleanup retry and shutdown quarantine semantics; pending cleanup
  is never retried by ordinary polling or Drop.
- Refuse oversized payload and foreground RUN requests before device state or
  HAL dispatch; preserve bounded background slices and finite wall-clock
  deadline limits.
- Document the implemented default timeouts (1s frame, 30s idle, 1s write),
  their validated maxima (60s, 300s, 30s), and that Accepted and foreground
  terminal/refused transitions schedule no background work. An Idle or Served
  slice can produce HAL effects before a background error closes the peer or
  enters CleanupPending. CLI serve wiring remains pending.
