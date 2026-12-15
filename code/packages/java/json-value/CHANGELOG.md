# Changelog

All notable changes to this package are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [0.1.0] - 2026-12-15

### Added

- Sealed `JsonValue` hierarchy of immutable records: `JsonObject` (insertion
  ordered), `JsonArray`, `JsonString`, `JsonNumber` (integer vs decimal kept
  distinct), `JsonBool`, `JsonNull`.
- `JsonValues.parse`, `parseNative`, `fromAst`, `fromToken`, `toNative`,
  `fromNative` per D20, with the unchecked `JsonValueError`.
- Strict RFC 8259 string decoding (escapes, `\uXXXX`, surrogate pairs, raw control
  characters rejected) and number validation, done here because the Java
  `GrammarLexer` returns STRING tokens undecoded and its NUMBER pattern is loose.
- Nesting limit (`MAX_DEPTH` = 128) for parsing, AST and native conversions. A linear bracket pre-scan rejects deeper text before the recursive grammar parser can exhaust the stack; catching `StackOverflowError` remains only as a backstop. A closing bracket with nothing open is rejected during the pre-scan.
- Number literals are capped at `MAX_NUMBER_LENGTH` (4,300 characters) so hostile input cannot force quadratic `BigInteger` parsing.
- Zero third-party dependencies; tests use `java/test-bootstrap`.
