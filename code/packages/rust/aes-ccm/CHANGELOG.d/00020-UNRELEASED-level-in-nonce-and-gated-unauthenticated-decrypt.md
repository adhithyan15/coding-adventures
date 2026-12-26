## Unreleased

### Changed

- **Breaking:** `decrypt_unauthenticated` is behind the new non-default feature
  `unauthenticated-decrypt`, takes the security level, and refuses every level
  but 4 with the new `CcmError::LevelHasMic`.

### Documented

- A key used at more than one security level needs the level in the nonce:
  CCM* does not bind it. A test shows the ambiguity and that level-distinct
  nonces remove it.

### Tests

- Fuzzing covers associated data around 0xfeff/0xff00, so the reference
  exercises the `ff fe` length form. Property CCM-P11.
