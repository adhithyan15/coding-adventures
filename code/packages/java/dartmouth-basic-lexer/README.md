# `java/dartmouth-basic-lexer`

1964 Dartmouth BASIC lexer for Java over the pinned
`code/grammars/dartmouth_basic/dartmouth_basic.tokens` grammar
(SHA-256 `a6a22f56ab55330cb39febf2559142a40e4e3bb0d697c67a2ab419c5bf633779`).

## API

- `DartmouthBasicLexer.loadTokenGrammar()` — returns the cached `TokenGrammar` loaded from bundled classpath resources (zero runtime filesystem I/O).
- `DartmouthBasicLexer.createDartmouthBasicLexer()` — returns a fresh `GrammarLexer`.
- `DartmouthBasicLexer.relabelLineNumbers(List<Token>)` — promotes line-leading `NUMBER` tokens to `LINE_NUM`.
- `DartmouthBasicLexer.suppressRemContent(List<Token>)` — preserves `KEYWORD("REM")` and the terminating `NEWLINE`, dropping comment tokens (and trailing `EOF` if unterminated).
- `DartmouthBasicLexer.tokenizeDartmouthBasic(String)` — validates source bounds & UTF-16 scalars, tokenizes case-insensitively with uppercase `KEYWORD` values, runs both hooks in reference order, rejects residual `UNKNOWN` tokens, and returns an immutable token list.

## 5-Class Security Showcase

1. **Input Size Cap (CWE-400)**: `MAX_SOURCE_LENGTH = 1_048_576` rejects oversized input prior to regex scanning with `SourceTooLargeException`.
2. **UTF-16 Scalar Validation (CWE-176)**: rejects lone high/low surrogates with `InvalidSurrogatesException` while allowing valid astral pairs.
3. **Closed Error Boundary & Zero Payload Reflection (CWE-209)**: closed `sealed` `DartmouthBasicLexerException` hierarchy (`serialVersionUID = 1L`) with static payload-blind diagnostics (`DBL-001`..`DBL-005`).
4. **Residual `UNKNOWN` Rejection (CWE-20)**: unrecognized characters outside `REM` comments throw `LexicalErrorException`; characters inside `REM` comments are stripped before validation.
5. **Null Safety & Immutability (CWE-374)**: null inputs/elements throw `NullInputException` (never raw `NullPointerException`), and all returned token lists are unmodifiable snapshots.
