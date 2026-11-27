# Changelog

- Unreleased: full opcode tables (188 single-byte + 67 atomic + 252 SIMD entries), `AtomicOpKind`/`SimdOpKind`, atomic/SIMD lookups, value equality on info classes. The `SimdOpKind.Const` variant is named `v128Const` (`const` is a reserved word).
- 0.1.0: Initial Dart opcode metadata for the MVP WASM subset.
