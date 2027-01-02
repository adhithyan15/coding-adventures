# `java/dartmouth-basic-parser`

1964 Dartmouth BASIC CST parser for Java over the pinned
`code/grammars/dartmouth_basic/dartmouth_basic.grammar` file
(SHA-256 `3aad87ff0db83b348f0d5f85176ea2478aef06e81327d72d66ce44fc4303f1b4`).

## API

- `DartmouthBasicParser.loadParserGrammar()` — returns the cached `ParserGrammar` loaded from bundled classpath resources (zero runtime filesystem I/O).
- `new DartmouthBasicParser(String)` / `DartmouthBasicParser.fromTokens(List<Token>)` — validates and stores an unmodifiable token snapshot.
- `parser.parse()` — parses `program` and enforces full consumption of all tokens before `EOF`.
- `DartmouthBasicParser.parseDartmouthBasic(String)` / `DartmouthBasicParser.parseDartmouthBasicTokens(List<Token>)` — one-shot helpers.

## 5-Class Security Showcase

1. **Input Size Cap (CWE-400)**: `MAX_SOURCE_LENGTH = 1_048_576` rejects oversized input before lexing with `SourceTooLargeException`.
2. **UTF-16 Scalar Validation (CWE-176)**: rejects lone high/low surrogates with `InvalidSurrogatesException` while allowing valid astral pairs.
3. **Token & Depth Bounds (CWE-400 / CWE-674)**: `MAX_TOKEN_COUNT = 65_536` and `MAX_NESTING_DEPTH = 128` across `(`, right-associative `^`, and unary `-` chains without false positives on wide flat expressions.
4. **Closed Error Boundary & Zero Payload Reflection (CWE-209)**: closed `sealed` `DartmouthBasicParseException` hierarchy (`serialVersionUID = 1L`) with static payload-blind diagnostics (`DBP-001`..`DBP-008`).
5. **Strict Consumption, Null Safety & Immutability (CWE-20 / CWE-374)**: rejects bare `NEWLINE`, trailing unconsumed tokens, empty direct token streams, and null inputs/elements; exposes an unmodifiable defensive snapshot from `getTokens()`.
