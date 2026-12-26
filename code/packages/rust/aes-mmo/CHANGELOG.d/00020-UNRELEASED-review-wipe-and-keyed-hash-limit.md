## Unreleased

- Intermediate hashes (long HMAC key, inner and outer pass, link key) stay in
  wipe-on-drop buffers. No public API or output change.
- Documented that `keyed_hash` takes at most `MAX_MESSAGE_LEN - 16` bytes.
