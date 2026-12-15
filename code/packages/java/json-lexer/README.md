# java/json-lexer

Tokenizes JSON text (RFC 8259) using the grammar-driven `GrammarLexer`.

```java
List<Token> tokens = JsonLexer.tokenize("{\"a\": [1, true]}");
// LBRACE STRING("\"a\"") COLON LBRACKET NUMBER("1") COMMA TRUE RBRACKET RBRACE EOF
```

The token definitions are an embedded copy of
[`code/grammars/json/json.tokens`](../../../grammars/json/json.tokens), so the
library never touches the filesystem. The one intentional difference is the
STRING pattern, which uses possessive quantifiers so very long strings do not
overflow the JVM regex stack (it accepts exactly the same strings).

Caveats for consumers: STRING tokens keep their quotes and raw escapes (the Java
`GrammarLexer` does not decode them), and the NUMBER pattern is loose. See
[json-value](../json-value), which does both jobs properly.

## Dependencies

- grammar-tools
- lexer

Tests use the in-repo [test-bootstrap](../test-bootstrap); no third-party code.

## Development

```bash
bash BUILD
```
