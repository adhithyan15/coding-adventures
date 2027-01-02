# JSON Serializer (Dart)

`coding_adventures_json_serializer` is a pure Dart RFC 8259 compact and pretty JSON serializer built on `coding_adventures_json_value` (D20).

## Features
- **Compact & Pretty Formatting**: `serialize`, `serializePretty`, `stringify`, and `stringifyPretty` with validated `SerializerConfig` (`indentSize` `0..64`, `indentChar` `' '` or `'\t'`, `sortKeys`, `trailingNewline`).
- **RFC 8259 String & Number Fidelity**: Escapes `"`, `\`, `\b`, `\f`, `\n`, `\r`, `\t`, and `0x00..0x1F` as `\u00xx`; keeps `/` unescaped; preserves `int`, `BigInt`, and finite `double` (`42.0`, `10000000000.0`).
- **Standing Rule #20 Compliance**: Centralized `constants.dart` and `messages.dart`, closed `sealed class JsonSerializerException`, and zero caller payload reflection.

## 5-Class Security Resilience Showcase
1. **Class 1 (CWE-400 Output & Node Budget Defense)**: Enforces `maxOutputBytes = 4194304` (4 MiB), `maxVisitedNodes = 100000`, and `indentSize <= 64`.
2. **Class 2 (CWE-674 Recursion Defense)**: Enforces `maxNestingDepth = 128` across both compact and pretty writers with a `StackOverflowError` backstop.
3. **Class 3 (CWE-116 Non-Finite & Surrogate Rejection)**: Rejects `NaN`, `Infinity`, `-Infinity`, and lone/reversed UTF-16 surrogates.
4. **Class 4 (CWE-209 Payload-Blind Diagnostics)**: Every exception carries a static message and enum code with zero echo of caller keys, strings, or numbers.
5. **Class 5 (Strict Configuration Validation)**: Closed `indentChar` allowlist (`' '` or `'\t'`) and bounded `indentSize` (`0..64`) prevent whitespace amplification attacks.
