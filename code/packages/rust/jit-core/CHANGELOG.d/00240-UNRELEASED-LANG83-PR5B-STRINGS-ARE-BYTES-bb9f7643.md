## Unreleased — LANG83 PR5b — strings are bytes

- The `RAW_BYTES_LITERAL_NAME` comment now lists every consumer that must refuse the name. The previous comment wrongly said no CIR backend lowers `str_const`; `riscv-backend` does.
- **Security review L2:** a UTF-8 `Bytes` literal used to lift to `Var(text)`, the CIR spelling of a name, so `call_builtin [Bytes(b"record")]` called the builtin `record` on the JIT while vm-core refused the module. Every `Bytes` now lifts to `RAW_BYTES_LITERAL_NAME`, and `JITCore` refuses to compile a function that carries one. Tests in `tests/raw_byte_operands.rs` (both fail on the previous lift).
- An `Operand::Bytes` literal lifts to CIR like the `Str` with the same bytes when it is UTF-8, and otherwise to `RAW_BYTES_LITERAL_NAME` (a name with a NUL, which nothing defines), never a lossy decode. The JIT still refuses every string op. `literal_type` of a `Bytes` operand is `"str"`. Tests construct strings with `Value::str`.

