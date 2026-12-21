- No *shipping* process registers these tools yet. The daemon does not assemble
  a host-profile tool runtime at all, so the tier gate, the capability checks,
  and every built-in definition other than smart-home are inert in production.
  Tracked separately; it needs an architectural decision rather than a patch.

## [0.1.0] — 2026-08-17

Initial release. Closes the gap between the D18D vault tool *declarations* and
the D18 vault *runtime*: the two tools were catalogued but had no handlers, so
`vault.request_lease` returned `ToolNotFound` at dispatch.

### Added

