# Changelog

## Unreleased

- Add an independently generated, language-neutral BVM01 protocol corpus for
  CRC, frame/COBS/ULEB, every scalar and variable-length payload API, tagged
  values with independent typed-field expectations, exact truncation errors,
  and selected malformed boundaries.
- Consume the corpus from the Rust protocol tests and check its Python reference
  in the package build.
