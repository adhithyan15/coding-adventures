# Changelog

## Unreleased

- Support legacy empty PING and exact four-byte nonce echo; reject other admitted PING lengths without changing program or fake-HAL state.

- Propagate fallible runtime cleanup through STOP and RESET_VM responses so
  tests observe a failure until retained HAL resources are released.
- Apply board request-envelope admission before loopback command dispatch and
  refuse invalid envelopes without replies or state changes.
- Keep the 300-cycle public handle-ownership regression test Clippy-clean by
  using its cycle number as the expected HAL token, preserving open, close, and
  ordering assertions.
- Bound FakeHal event retention to 128 entries, drop newest events on overflow,
  and expose sticky overflow evidence with an explicit observer reset.
