- Refactor `open_channel_key_grant` onto a shared `verify_grant_bindings` path
  so the receiver-key-free and unwrapping entry points cannot drift on binding
  order or stable error codes. No behavior change: every pre-existing opening
  fixture still produces its declared code, now asserted against both entry
  points. A raise from `Ed25519.verify` is folded into the same
  `invalid_signature` result the false return already produced, so the
  post-unwrap rescue no longer has to distinguish the two.

## 0.1.0 - 2026-08-14

