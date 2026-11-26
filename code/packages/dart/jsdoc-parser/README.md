# coding_adventures_jsdoc_parser (Dart)

JSDoc parser driven by the compiled `jsdoc.grammar` grammar. The
Dart lane of the Rust `jsdoc-parser` crate — one language definition
(`code/grammars/jsdoc/jsdoc.grammar`) powers every implementation.

```dart
import 'package:coding_adventures_jsdoc_parser/jsdoc_parser.dart';

final ast = parseJsdoc('@type {number}\n');
print(ast.ruleName);
// document
```

The input is the interior of a `/** ... */` block comment: the
caller strips the surrounding markers (an upstream comment-extractor
stage owns that, per the reference).

## API

- `parseJsdoc(source)` parses into an `ASTNode` rooted at
  `document`.
- `tryParseJsdoc(source)` is the nullable twin: `null` instead of
  throwing, with idiomatic Dart nullability.
- `createJsdocParser(source)` returns the underlying `GrammarParser`
  with the JSDoc grammar and the recursion-depth guard
  (`maxRuleDepth` 200) enabled.
- Lex failures throw the engine's `LexerError`; syntax failures
  throw `GrammarParseError`.

## Graceful degradation past the depth cap

Unlike every sibling lane, exceeding the cap here does not error:
`unknown_tag`'s deliberate catch-all sweeps the too-deep sequence,
so over-cap input still parses as an unstructured unknown tag. 48
levels keep a genuine `parenthesized_type` node; 49 degrade — both
re-measured on this engine and pinned by test, identical to the
reference.

## Deliberate divergences from the reference

- Errors propagate as the structured engine errors instead of a
  `Result<String>`, and the nullable twin returns null instead of
  `Err(String)`: Dart lanes throw or return null (the lexer/parser
  precedent) rather than stringifying errors.
