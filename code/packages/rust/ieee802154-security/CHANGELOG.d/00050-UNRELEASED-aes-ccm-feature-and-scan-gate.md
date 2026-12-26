## Unreleased

- Level `Enc` decryption now enables the `unauthenticated-decrypt` feature of
  `aes-ccm` and passes it the level. No change to this crate's API or output.
- The comparison gate refuses a file whose unit-test marker is not a module
  that ends the file (early module, block comment, multi-line string).
