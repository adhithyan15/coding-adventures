# coding_adventures_haskell_parser (Dart)

Haskell parser backed by compiled versioned parser grammars. The
Dart lane of the Rust `haskell-parser` crate — one grammar per
version (`code/grammars/haskell/haskell*.grammar`) powers every
implementation.

```dart
import 'package:coding_adventures_haskell_parser/haskell_parser.dart';

final tree = parseHaskell('x', '2010');
print(tree.ruleName); // file
```

## API

- `parseHaskell(source, version)` parses under exactly one version
  (`'1.0'` … `'2010'`), returning an `ASTNode` rooted at `file`.
- `createHaskellParser(source, version)` builds the wired
  `GrammarParser` with the recursion-depth guard enabled.
- `supportedHaskellParserVersions`,
  `resolveHaskellParserVersion`, and `parserGrammarForVersion`
  mirror the reference constants and helpers.
- `maxRuleDepth` (180) caps parser recursion: deeply-nested input
  fails cleanly instead of overflowing the stack.

## Deliberate divergences from the reference

- Failures throw instead of returning `Result`: unknown versions
  throw `ArgumentError` (same message text), lex failures
  propagate the engine's structured `LexerError`, and syntax
  errors propagate `GrammarParseError` (the reference wraps the
  latter in a `'Haskell parse failed: …'` string).
