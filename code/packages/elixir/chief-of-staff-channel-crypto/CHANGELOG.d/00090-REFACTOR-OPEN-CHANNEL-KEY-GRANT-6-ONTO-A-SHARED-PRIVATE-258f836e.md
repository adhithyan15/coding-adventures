- Refactor `open_channel_key_grant/6` onto a shared private
  `verify_grant_bindings!/5` so the receiver-key-free and unwrapping entry
  points cannot drift on binding order or stable error codes. No behavior
  change: every pre-existing opening fixture still produces its declared code,
  now asserted against both entry points.

## 0.1.0 - 2026-08-14

