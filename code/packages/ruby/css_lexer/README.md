# css-lexer

Tokenizes CSS source code using the grammar-driven lexer engine

## Dependencies

- grammar-tools
- lexer
- directed-graph
- state-machine

## Development

```bash
# Run tests
bash BUILD
```

## Input rules

`CodingAdventures::CssLexer.tokenize` raises `TypeError` for a non-String and
`CodingAdventures::Lexer::LexerError` for invalid text or a source over
`MAX_SOURCE_BYTES` (2 MiB) or `MAX_TOKENS` (262144). These mirror
[`css-lexer.warrant`](../../../specs/css-lexer.warrant). The token limit bounds
the result, not the time: the Ruby lexer engine is quadratic (#22201).

## Coverage

`bundle exec rake coverage` runs `scripts/coverage.rb`: the tests under Ruby's
`Coverage`, plus one extra process for each arm of the compiled grammar's
`unless defined?(GT)` guard, with all counts added together.

## Weakness classes

The CWE classes this package declares, each attacked by a `cwe_<id>_` test, are
listed in [`css_lexer-ruby.hardening.json`](../../../specs/css_lexer-ruby.hardening.json).
