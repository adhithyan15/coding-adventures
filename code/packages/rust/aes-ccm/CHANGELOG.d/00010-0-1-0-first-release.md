## 0.1.0

### Added

- AES-CCM (RFC 3610, SP 800-38C) and CCM* (IEEE 802.15.4 levels 1 to 7) on the
  fixed-work AES-128 block, checking the tag before any plaintext is written.
  `no_std`. Issue #23427.
