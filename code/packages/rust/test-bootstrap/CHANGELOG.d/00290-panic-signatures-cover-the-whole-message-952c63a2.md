## Panic signatures are taken from the whole message

### Fixed

- The crash signature is hashed from the full panic text, streamed in constant extra memory, and
  only the stored message is cut. Closing what the 4 KiB cut left open is gone: it could stop
  minimization when text followed the bracket, and it let two long unbalanced messages collide.
- This replaces the earlier note that a cut message is closed to match its uncut form.
