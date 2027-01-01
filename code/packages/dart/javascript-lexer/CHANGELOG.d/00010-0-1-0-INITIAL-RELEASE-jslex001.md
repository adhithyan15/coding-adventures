## 0.1.0

- Initial Dart lane of `javascript-lexer` (`coding_adventures_javascript_lexer`):
  pure grammar-driven lexical analyzer supporting all 15 embedded editions
  (`javascript`, `es1`, `es3`, `es5`, `es2015`..`es2025`, plus `es6` alias)
  compiled with `coding_adventures_grammar_tools` (including F10 declarative
  `startMode` and `transitions` rules, answering bare `RBRACE` in template
  modes with `set-mode div` per #21923).
- Standing Rule #20 compliance: centralized `constants.dart` and
  `messages.dart`, closed `sealed class JavascriptLexerException`, zero
  caller payload reflection, 1 MB source length cap, and UTF-16 surrogate
  validation enforced before version resolution.
- Verified against `language-frontends-v1` (`cases.json` and all 15
  `grammars.json` SHA-256 digests), #21923 template-`RBRACE` linear-time
  tests across `es2015`..`es2025`, 5-Class Security Showcase, 200-case PRNG
  property test, and 10,000-iteration fuzz loop.
