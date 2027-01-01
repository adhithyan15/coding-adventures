# JSON Value (Dart)

`coding_adventures_json_value` is a pure Dart implementation of the D20 RFC 8259 JSON value model, AST converter, and strict parser.

## Features
- **Closed Immutable Value Domain**: `sealed class JsonValue` (`JsonNull`, `JsonBool`, `JsonNumber`, `JsonString`, `JsonArray`, `JsonObject`) with defensive `List.unmodifiable` / `Map.unmodifiable` storage and deep value `==` / `hashCode`.
- **Exact Numeric Semantics**: Preserves `int`, arbitrary-precision `BigInt`, and finite `double` (`1 != 1.0`).
- **Strict RFC 8259 Validation**: Compensates for `dart/json-lexer`'s `escapeMode: 'none'` and permissive `NUMBER` regex with strict escape decoding, UTF-16 surrogate pair handling, control-character rejection (`< 0x20`), and RFC 8259 number matching.
- **Standing Rule #20 Compliance**: Centralized `constants.dart` and `messages.dart`, closed `sealed class JsonValueException`, and zero caller payload reflection.

## 5-Class Security Resilience Showcase
1. **Class 1 (CWE-400 Resource Exhaustion Defense)**: Enforces `maxSourceBytes = 1048576`, `maxNumberLength = 4300`, `maxNestingDepth = 128`, and `maxVisitedNodes = 100000`.
2. **Class 2 (CWE-674 Uncontrolled Recursion & Cycle Defense)**: String-aware bracket depth scan (rejecting unbalanced negative depth) before parsing and `Set.identity()` cycle detection in `fromNative`.
3. **Class 3 (CWE-116 / Surrogate & Control-Char Defense)**: Rejects raw control characters (`< 0x20`), invalid escape sequences, and lone/reversed UTF-16 surrogates in both input text and `\uXXXX` escapes.
4. **Class 4 (CWE-209 Payload-Blind Diagnostics)**: Every exception carries a static message and enum code with zero echo of caller JSON text, strings, keys, or numbers.
5. **Class 5 (State Tampering & Ownership Defense)**: Defensive immutable copies on `JsonArray` and `JsonObject` prevent post-construction mutation; `toNative` returns fresh mutable containers.
