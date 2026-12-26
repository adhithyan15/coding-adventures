## Unreleased

### Added

- A default `std` feature. Without it the crate is `no_std` and offers only
  `aes128_encrypt_block_fixed`, so embedded users (first: `aes-cmac`, #23428)
  get the fixed-work path without the table-based interface or `gf256`.
- FIPS 197 known answers for the fixed block also run with
  `--no-default-features`.
