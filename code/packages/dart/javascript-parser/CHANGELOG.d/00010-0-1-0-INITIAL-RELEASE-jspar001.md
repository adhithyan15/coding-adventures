## 0.1.0

- Initial Dart lane of `javascript-parser` (`coding_adventures_javascript_parser`):
  pure grammar-driven recursive-descent parser supporting all 15 embedded
  editions (`javascript`, `es1`, `es3`, `es5`, `es2015`..`es2025`, plus `es6`
  alias) compiled with `coding_adventures_grammar_tools`.
- Standing Rule #20 compliance: centralized `constants.dart` and
  `messages.dart`, closed `sealed class JavascriptParserException`, zero
  caller payload reflection, 65,536 token count cap, and unified 64-level
  nesting depth ceiling covering delimiters (`()`, `{}`, `[]`) and prefix
  operator chains (`!`, `~`, `+`, `-`, `++`, `--`, `typeof`, `void`,
  `delete`, `await`, `yield`).
- Maps `GrammarDepthExceededError` from `coding_adventures_parser` (#22378)
  directly to `JavascriptParseException.nestingTooDeep()` before catching
  general `GrammarParseError`, with a `StackOverflowError` backstop.
- Verified against `language-frontends-v1` (`cases.json` AST projection and
  all 15 `grammars.json` SHA-256 digests), edition feature tests across all
  15 editions, flat comparison-list depth test, 5-Class Security Showcase,
  200-case PRNG property test, and 10,000-iteration fuzz loop.
