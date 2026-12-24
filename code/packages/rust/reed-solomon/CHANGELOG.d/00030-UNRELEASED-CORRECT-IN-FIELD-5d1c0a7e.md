## Unreleased — correction over a caller-chosen field

### Added

- `correct_in_field(codeword, n_check, b, field)`: in-place correction over any
  `gf256::Field` where 2 generates the field (Data Matrix uses `0x12D`).
  Returns the number of bytes changed and re-checks every syndrome before
  claiming success.

### Changed

- The decoding pipeline is now generic over the field; `decode` and
  `decode_with_base` share it and now also refuse a "correction" whose result
  is not a codeword.
