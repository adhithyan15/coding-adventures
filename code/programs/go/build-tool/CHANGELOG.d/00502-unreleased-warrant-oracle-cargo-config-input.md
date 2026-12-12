## Unreleased — Track the Warrant oracle's copied Cargo config

- The build graph now selects and hashes the canonical Rust workspace Cargo
  config for `python/warrant-oracle`. Its CRC control copies this file into a
  temporary mirror before invoking Cargo, so config edits must invalidate the
  oracle package. Regression coverage checks the selected Windows front and
  that both config and checker edits change the package hash.
