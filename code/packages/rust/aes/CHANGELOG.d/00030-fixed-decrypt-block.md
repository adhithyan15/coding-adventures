## Unreleased

### Added

- `aes128_decrypt_block_fixed`: the AES-128 inverse cipher with fixed memory
  and no secret-indexed table, also without `std` (first user: `aes-keywrap`,
  #23430). The optimized-IR gate checks it like the encryption.

### Changed

- The key expansion is always inlined, so that both audited boundaries stay
  free of helper calls.
