# coding_adventures_scilab_parser (Dart)

Scilab parser driven by the compiled `scilab.grammar` grammar. The
Dart lane of the Rust `scilab-parser` crate — one language definition
(`code/grammars/scilab/scilab.grammar`) powers every implementation.

```dart
import 'package:coding_adventures_scilab_parser/scilab_parser.dart';

final ast = parseScilab('x = 5\n');
print(ast.ruleName);
// program
```

## API

- `parseScilab(source)` parses into an `ASTNode` rooted at
  `program`.
- `tryParseScilab(source)` is the nullable twin: `null` instead of
  throwing, with idiomatic Dart nullability. Like the reference's
  `Result`-returning `try_parse_scilab`, it is fully fallible —
  lexical errors become `null` too.
- `createScilabParser(source)` returns the underlying `GrammarParser`
  with the Scilab grammar and the recursion-depth guard
  (`maxRuleDepth` 125) enabled.
- Lex failures throw the engine's `LexerError`; syntax failures and
  depth-cap trips throw `GrammarParseError`.

## Deliberate divergences from the reference

- Errors propagate as the structured engine errors instead of
  panicking or a `Result<String>`, and the nullable twin returns
  null instead of `Err(String)`: Dart lanes throw or return null
  (the lexer/parser precedent) rather than stringifying errors.
- All seven recursion-shape boundaries were re-measured on this
  engine and pinned by test; every one matches the reference
  exactly (parens 7/8, power 53/54, nested `if` 27/28, matrix 6/7,
  chained assignment 108/109, nested calls 6/7, unary chain 107/108
  — same grammar cascade, same depth counting at cap 125).
