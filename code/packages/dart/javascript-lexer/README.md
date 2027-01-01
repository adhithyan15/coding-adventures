# JavaScript Lexer (Dart)

`coding_adventures_javascript_lexer` is a pure Dart, grammar-driven lexical analyzer for JavaScript supporting 15 embedded editions (`javascript`, `es1`, `es3`, `es5`, and `es2015`..`es2025`, plus the `es6` alias for `es2015`).

## Features
- **Embedded Grammars**: 15 precompiled token grammars embedded as native Dart code. Zero runtime filesystem dependencies.
- **Declarative Mode Transitions (F10)**: Full support for `startMode` and `transitions` across `es2015`..`es2025`, including bare-`RBRACE` template-to-`div` transitions (#21923) for linear-time lexing of unterminated template literals.
- **Standing Rule #20 Compliance**: 100% centralized diagnostics isolated in `lib/src/messages.dart` with sealed, closed exception types and zero payload reflection.
- **CWE-400 Defense**: 1 MB (`1,048,576` code units) source size limit and UTF-16 surrogate validation enforced before version resolution.

## 5-Class Security Resilience Showcase
1. **Class 1 (CWE-400 Source Length DoS Defense)**: Rejects oversized inputs exceeding 1 MB without memory exhaustion.
2. **Class 2 (CWE-400 Lone / Reversed UTF-16 Surrogates)**: Rejects malformed UTF-16 code units safely.
3. **Class 3 (CWE-209 Payload Confidentiality)**: Exceptions never echo caller JavaScript code or version strings.
4. **Class 4 (Multi-Edition Version Resolution)**: Supports canonical editions (`javascript`, `es1`, `es3`, `es5`, `es2015`..`es2025`) and the `es6` alias, rejecting unrecognized editions safely.
5. **Class 5 (CWE-1333 / Algorithmic Complexity in Template Modes)**: Bare `}` inside unterminated template modes transitions immediately to `div` (#21923), lexing 100,000 braces in linear time.
