# Changelog

## Unreleased

- Add the native PF-047b `BrowserBoard` adapter over the real Board VM client,
  loopback board, runtime, and recording fake HAL. The browser worker and WASM
  producer remain separate follow-up stages.
- Account for bounded observation loss: retain a 128-event HAL prefix, present
  at most 24 events, and report `omitted_event_count` as measured HAL drops plus
  presentation omissions. No dropped detail is synthesized.
- Preserve the real session token through observer reset so STOP closes the
  actual session. Reject uncertain or nonconforming state while still attempting
  cleanup, and keep cleanup failure visible.
- Require confirmed STOP/close custody before another run, preserve cleanup
  quarantine across response loss, and complete cleanup before reporting a
  wrapped virtual-clock delta.
- Verify rejected public instruction budgets leave the same adapter session
  usable for a valid run, reset, and another valid run.
