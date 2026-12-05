# Changelog

## Unreleased

- Add an independently generated, language-neutral BVM01 protocol corpus for
  CRC, frame/COBS/ULEB, every scalar and variable-length payload API, tagged
  values with independent typed-field expectations, exact truncation errors,
  and selected malformed boundaries.
- Consume the corpus from the Rust protocol tests and check its Python reference
  in the package build.
- Reject zero bytes inside COBS data spans; add the shared malformed-frame vector and retain canonical 254/508-byte full-run encoding.
