## Unreleased — LANG83 PR5b — strings are bytes

- The VM operand helpers handle `Operand::Bytes` (a string of its bytes; `0` as an integer), and build strings with `Value::str` now that a VM string is bytes.

