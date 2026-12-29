# Never consume an F12 `LEX_ERROR` token

The lexer's one-token-at-a-time API (`lexer.GrammarLexer.NextTokenInMode`,
F12) turns text it cannot lex into a token of type `lexer.TokenLexError`
with `TypeName` `"LEX_ERROR"` (`lexer.LexErrorTypeName`), so that a parse
fails only if it needs that text. That holds only if no grammar element
accepts one. A literal matched by value alone, so with `enum` reserved,
`x.enum` would have parsed with the error token standing in for `"enum"`.

- The compiled engine refuses a LEX_ERROR, recognised by either mark (type
  or type name, so a grammar that declares its own `LEX_ERROR` token cannot
  smuggle one in), in literal matches, token references (even one spelled
  `LEX_ERROR`) and the leading-token alternative run. Each still records its
  expected-token failure, in order.
- Nothing can step over a LEX_ERROR, so the EOF the lexer returns after one
  is never reached and never counts as a successful end of input.
- `tokenTypeName` maps `TokenLexError` to `"LEX_ERROR"`.
- New suite `lex_error_test.go` (5 tests, modelled on the Rust port's
  `lex_error_tokens.rs`, with positive controls): literals, references,
  alternation runs, nullable start rules, an explicit `EOF`, a negative
  lookahead and an optional before the error, and each mark alone. Negative
  controls removing each guard make it fail.
