## Unreleased — LANG83 A3 — host byte ops: review fixes

`host_read_byte` passes its end-of-input value as an `int64` on the textual IL path (it was truncated to `int32`). New `binary_op_support` refuses the host ops on the binary CIL path.

