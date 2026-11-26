# coding_adventures_dartmouth_basic_parser (Dart)

Dartmouth BASIC parser driven by the compiled
`dartmouth_basic.grammar` grammar. The Dart lane of the Rust
`dartmouth-basic-parser` crate — one language definition
(`code/grammars/dartmouth_basic/dartmouth_basic.grammar`) powers
every implementation.

```dart
import 'package:coding_adventures_dartmouth_basic_parser/dartmouth_basic_parser.dart';

final ast = parseDartmouthBasic('10 LET X = 5\n20 PRINT X\n30 END\n');
print(ast.ruleName);
// program
```

## API

- `parseDartmouthBasic(source)` parses into an `ASTNode` rooted at
  `program` (children are `line` nodes: LINE_NUM, optional
  `statement`, NEWLINE).
- `tryParseDartmouthBasic(source)` is the nullable twin: `null`
  instead of throwing, with idiomatic Dart nullability. The
  reference exposes no `Result`-returning twin (its depth tests
  call the factory directly); this twin exists for lane API
  consistency.
- `createDartmouthBasicParser(source)` returns the underlying
  `GrammarParser` with the Dartmouth BASIC grammar and the
  recursion-depth guard (`maxRuleDepth` 120) enabled.
- Lex failures throw the engine's `LexerError`; syntax failures and
  depth-cap trips throw `GrammarParseError`.

## Deliberate divergences from the reference

- Errors propagate as the structured engine errors instead of
  panicking: Dart lanes throw (the lexer/parser precedent) rather
  than aborting the isolate.
- All three recursion-shape boundaries were re-measured on this
  engine and pinned by test; every one matches the reference
  exactly (parens 22/23, power 111/112, array-index 18/19 — same
  grammar cascade, same depth counting at cap 120).
