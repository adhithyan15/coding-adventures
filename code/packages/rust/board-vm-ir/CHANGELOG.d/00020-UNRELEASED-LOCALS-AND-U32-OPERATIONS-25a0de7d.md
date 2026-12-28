## Unreleased — Locals and u32 operations

- Decode, encode and validate `LOCAL_GET`/`LOCAL_SET` and the twelve `u32` operations (`0x60..=0x6B`) from BVM02. An index at or above `MAX_LOCALS` (8) is rejected before execution as `ValidateError::LocalOutOfRange`. Add `encode_op`/`encoded_len`, the exact inverse of `decode_next`, and make `stack_effect` public for static analyses.
