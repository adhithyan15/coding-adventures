## Unreleased — LANG83 A3 — host byte ops: review fixes

`host_read_byte` accepts any `i64` end-of-input operand; it refused values outside `0..=255`.

