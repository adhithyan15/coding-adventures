# css-parser

Parses CSS source code into an AST using the grammar-driven parser engine

## Dependencies

- grammar-tools
- lexer
- parser
- css-lexer
- directed-graph
- state-machine

## Development

```bash
# Run tests
bash BUILD
```

## Coverage

`bundle exec rake coverage` runs `scripts/coverage.rb`: the tests under Ruby's
`Coverage`, plus one extra process for each arm of the compiled grammar's
`unless defined?(GT)` guard, with all counts added together.

## Weakness classes

The CWE classes this package declares, each attacked by a `cwe_<id>_` test, are
listed in [`css_parser-ruby.hardening.json`](../../../specs/css_parser-ruby.hardening.json).
