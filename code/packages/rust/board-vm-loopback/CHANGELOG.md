# Changelog

## Unreleased

- Propagate fallible runtime cleanup through STOP and RESET_VM responses so
  tests observe a failure until retained HAL resources are released.
- Apply board request-envelope admission before loopback command dispatch and
  refuse invalid envelopes without replies or state changes.
