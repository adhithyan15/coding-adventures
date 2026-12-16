# java/json-parser

Parses JSON text into a generic AST using the grammar-driven `GrammarParser`.

```java
ASTNode ast = JsonParser.parse("{\"a\": [1, 2]}");   // throws LexerError / GrammarParseError
```

The grammar is an embedded copy of
[`code/grammars/json/json.grammar`](../../../grammars/json/json.grammar) (four
rules: `value`, `object`, `pair`, `array`), so the library never touches the
filesystem. `parse` also rejects trailing tokens after the first value, which
the generic parser would otherwise ignore. Note that the generic parser wraps the
start rule twice, so the root is `value(value(...))`.

Turning the AST into typed values is the job of [json-value](../json-value).

## Dependencies

- grammar-tools
- lexer
- parser
- json-lexer

Tests use the in-repo [test-bootstrap](../test-bootstrap); no third-party code.

## Development

```bash
bash BUILD
```
