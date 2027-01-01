## 0.1.0

- Initial Dart lane of `dartmouth-basic-parser`
  (`coding_adventures_dartmouth_basic_parser`): pure grammar-driven parser for
  1964 Dartmouth BASIC backed by `coding_adventures_dartmouth_basic_lexer` and
  `coding_adventures_parser`, embedding the compiled 27-rule
  `dartmouth_basic.grammar` (SHA-256
  `3aad87ff0db83b348f0d5f85176ea2478aef06e81327d72d66ce44fc4303f1b4`).
- Standing Rule #20 compliance: centralized `constants.dart` and
  `messages.dart`, closed `sealed class DartmouthBasicParseException` with zero
  caller payload reflection, source length cap (1 MiB), UTF-16 scalar
  validation, token count cap (65,536), parenthesis/right-recursive `CARET`
  (`^`)/unary `MINUS` depth guard (`maxNestingDepth = 128`), and mapping of
  `LexerError`, `GrammarDepthExceededError`, `StackOverflowError`, and
  `GrammarParseError`.
- Verified against `dartmouth-basic-v1` (pinned SHA-256 digests and token/AST
  vectors), 5-Class Security Showcase, 200-case PRNG property tests, and
  10,000-iteration fuzz loop.
