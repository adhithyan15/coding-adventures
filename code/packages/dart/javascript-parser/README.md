# JavaScript Parser (Dart)

`coding_adventures_javascript_parser` is a pure Dart, grammar-driven syntax analyzer for JavaScript supporting 15 embedded editions (`javascript`, `es1`, `es3`, `es5`, and `es2015`..`es2025`, plus the `es6` alias for `es2015`).

## Features
- **Embedded Grammars**: 15 precompiled parser grammars embedded as native Dart code. Zero runtime filesystem dependencies.
- **Standing Rule #20 Compliance**: 100% centralized diagnostics isolated in `lib/src/messages.dart` with sealed, closed exception types and zero payload reflection.
- **CWE-400 Defense**: 65,536 token count ceiling prevents memory exhaustion.
- **CWE-674 Defense**: Unified 64-level nesting depth counter covers parentheses, braces, brackets, and consecutive prefix-operator chains (`!`, `~`, `+`, `-`, `++`, `--`, `typeof`, `void`, `delete`, `await`, `yield`). Maps `GrammarDepthExceededError` (#22378) directly to `JavascriptParseException.nestingTooDeep()` with a `StackOverflowError` backstop.

## 5-Class Security Resilience Showcase
1. **Class 1 (CWE-400 Token Count Ceiling Defense)**: Rejects oversized token streams (> 65,536 tokens).
2. **Class 2 (CWE-674 Delimiter Nesting Depth Defense)**: Rejects deeply nested `(`, `{`, `[` exceeding 64 levels.
3. **Class 3 (CWE-674 Chained Prefix Operators & Mixed Nesting)**: Counts runs of prefix operators (`!`, `~`, `typeof`, `void`, `delete`, `await`, `yield`, etc.) towards nesting depth and maps engine `GrammarDepthExceededError` cleanly.
4. **Class 4 (CWE-209 Payload-Blind Diagnostics & Confidentiality)**: Syntax and version exceptions never echo caller JavaScript code or version strings.
5. **Class 5 (Grammar & AST Conformance Across Editions)**: Validates AST shape across all 15 supported editions, matching neutral fixtures.
