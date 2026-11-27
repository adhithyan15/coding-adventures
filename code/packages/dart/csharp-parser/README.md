# coding_adventures_csharp_parser (Dart)

C# parser backed by compiled versioned parser grammars. The Dart
lane of the Rust `csharp-parser` crate — one grammar per version
(`code/grammars/csharp/csharp*.grammar`) powers every
implementation.

```dart
import 'package:coding_adventures_csharp_parser/csharp_parser.dart';

final tree = parseCSharp('class Hello {}', '12.0');
print(tree.ruleName); // compilation_unit
```

## API

- `parseCSharp(source, version)` parses under exactly one version
  (`'1.0'` … `'12.0'`), returning an `ASTNode` rooted at
  `compilation_unit`.
- `createCSharpParser(source, version)` builds the wired
  `GrammarParser` with the recursion-depth guard enabled.
- `supportedCSharpParserVersions`, `resolveCSharpParserVersion`,
  and `parserGrammarForVersion` mirror the reference constants and
  helpers.
- `maxRuleDepth` (190) caps parser recursion: deeply-nested input
  fails cleanly instead of overflowing the stack. Plain
  parenthesised nesting parses cleanly to 8 levels (10 trips) on
  this engine, matching the reference's measured headroom.

## Deliberate divergences from the reference

- Failures throw instead of returning `Result`: unknown versions
  throw `ArgumentError` (same message text), lex failures
  propagate the lexer's errors, and syntax errors propagate
  `GrammarParseError` (the reference wraps the latter in a
  `'C# parse failed: …'` string).
- This lane rides the shared-engine angle-bracket-splitting fix
  (cherry-picked onto this branch; it promotes with the
  java-parser lane's engine commit): a merged `>>` / `>>>` token
  re-splits into `GREATER_THAN` closers when the grammar expects
  one, with a backtrack-safe undo log and bounded memo
  invalidation.
