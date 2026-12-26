## 0.1.0

### Added

- AES key wrap and unwrap (RFC 3394, SP 800-38F KW) under a 128-bit key on the
  fixed-work AES-128 block, releasing nothing when the integrity check fails.
  `no_std`. Issue #23430.
