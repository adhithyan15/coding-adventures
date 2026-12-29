## Unreleased — the slot traits are sealed as (filler, backend) pairs

- **Security.** A crate that owned a backend could write
  `impl PwmSlot<Liar> for Present`, advertising PWM with no
  `UnoR4PwmBackend` behind it. Each slot trait now also requires a private
  `Fits<B, Tag>` that only the port implements. Two `compile_fail` doctests
  forge it both ways.
- `storage_size` answers `UnsupportedMode` on a board without storage.
- The TCP and UDP token calls answer `UnsupportedMode` on a board whose set
  lacks the feature, including a Minima over a backend with sockets.
