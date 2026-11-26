# coding_adventures_q_parser (Dart)

Q parser driven by the compiled `q.grammar` grammar. The Dart lane
of the Rust `q-parser` crate — one language definition
(`code/grammars/q/q.grammar`) powers every implementation.

```dart
import 'package:coding_adventures_q_parser/q_parser.dart';

final ast = parseQ('f:{[x;y] x+y}\nf 2 3\n');
print(ast.ruleName);
// program
```

## API

- `parseQ(source)` parses into an `ASTNode` rooted at
  `program`.
- `tryParseQ(source)` is the nullable twin: `null` instead of
  throwing, with idiomatic Dart nullability. Like the reference's
  `Result`-returning `try_parse_q`, it is fully fallible —
  lexical errors become `null` too.
- `createQParser(source)` returns the underlying `GrammarParser`
  with the Q grammar and the recursion-depth guard
  (`maxRuleDepth` 32) enabled.
- Lex failures throw the engine's `LexerError`; syntax failures and
  depth-cap trips throw `GrammarParseError`.

## Deliberate divergences from the reference

- Errors propagate as the structured engine errors instead of
  panicking or a `Result<String>`, and the nullable twin returns
  null instead of `Err(String)`: Dart lanes throw or return null
  (the lexer/parser precedent) rather than stringifying errors.
- All three recursion-shape boundaries were re-measured on this
  engine and pinned by test; every one matches the reference
  exactly (parens 13/14, flat chain 26/27 terms, function literals
  4/5 — same grammar cascade, same depth counting at cap 32).
