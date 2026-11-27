# coding_adventures_java_parser (Dart)

Java parser backed by compiled versioned parser grammars. The
Dart lane of the Rust `java-parser` crate — one grammar per
version (`code/grammars/java/java*.grammar`) powers every
implementation.

```dart
import 'package:coding_adventures_java_parser/java_parser.dart';

final tree = parseJava('class Hello { }', '21');
print(tree.ruleName); // program
```

## API

- `parseJava(source, version)` parses under exactly one version
  (`'1.0'` … `'21'`), returning an `ASTNode` rooted at `program`.
- `createJavaParser(source, version)` builds the wired
  `GrammarParser` with the recursion-depth guard enabled.
- `supportedJavaParserVersions`, `resolveJavaParserVersion`, and
  `parserGrammarForVersion` mirror the reference constants and
  helpers.
- `maxRuleDepth` (180) caps parser recursion: deeply-nested input
  fails cleanly instead of overflowing the stack.

## Deliberate divergences from the reference

- Failures throw instead of returning `Result`: unknown versions
  throw `ArgumentError` (same message text), lex failures
  propagate the lexer's errors, and syntax errors propagate
  `GrammarParseError` (the reference wraps the latter in a
  `'Java parse failed: …'` string).
- This lane required a shared-engine fix, committed separately on
  this branch: contextual angle-bracket splitting (a merged `>>` /
  `>>>` token re-splits into `GREATER_THAN` closers when the
  grammar expects one) with a backtrack-safe undo log and bounded
  memo invalidation. The engine suite stays green.
