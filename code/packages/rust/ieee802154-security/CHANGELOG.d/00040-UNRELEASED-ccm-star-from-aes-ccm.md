## Unreleased: CCM* comes from the `aes-ccm` crate

Refs #23719.

- The private CBC-MAC and counter-mode code is removed. `seal_frame`,
  `seal_zigbee`, `SecuredFrameParts` and `hazmat` call `aes-ccm`, which decides
  what is CCM*'s message and what is associated data at each security level.
  The public API and the bytes on the air are unchanged.
- The crate no longer depends on the AES or constant-time-compare crates
  directly.
- `SecurityError::UnsupportedMicLength` is kept but is no longer produced.
- A unit test puts back the #23719 defect (payload passed as the message at a
  MIC-only level) and checks that the Annex C beacon MIC notices.
- The comparison gate now cuts each file at its unit-test module, not at the
  first `#[cfg(test)]`.
