# Changelog

## 0.1.1 - 2026-12-23

- Removed the third-party `hex` dependency (A8, issue #22231). The crate has
  no dependencies. A private `base16` module reads and writes the digit pairs;
  decoding refuses odd lengths and non-hex characters with the same
  `line N: invalid hex` error, and the encoded records are unchanged.

- Initial Rust port of the Intel 4004 Intel HEX packager.
