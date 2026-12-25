- Refactor `OpenChannelKeyGrant` onto a shared `verifyGrantBindings` path so the
  receiver-key-free and unwrapping entry points cannot drift on binding order or
  stable error codes. No behavior change: every pre-existing opening fixture
  still produces its declared code, now asserted against both entry points.
