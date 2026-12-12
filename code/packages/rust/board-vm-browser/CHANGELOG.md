# Changelog

## Unreleased

- Add the native PF-047b `BrowserBoard` adapter over the real Board VM client,
  loopback board, runtime, and recording fake HAL. The browser worker and WASM
  producer remain separate follow-up stages.
- Require confirmed STOP/close custody before another run, preserve cleanup
  quarantine across response loss, and complete cleanup before reporting a
  wrapped virtual-clock delta.
- Verify rejected public instruction budgets leave the same adapter session
  usable for a valid run, reset, and another valid run.
