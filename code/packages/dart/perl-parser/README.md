# coding_adventures_perl_parser (Dart)

Perl parser driven by compiled `perl.grammar` grammars. The Dart
lane of the Rust `perl-parser` crate — the unversioned LANG81
execution grammar plus one table per LANG84 inventory release
(`code/grammars/perl/perl<release>.grammar`) powers every
implementation.

```dart
import 'package:coding_adventures_perl_parser/perl_parser.dart';

final tree = parsePerl('print(1+2*3);');
print(tree.ruleName); // program
```

## API

- `parsePerl(source)` parses the accepted Perl subset with the
  unversioned LANG81 grammar, rejecting trailing or malformed
  syntax.
- `releaseParserGrammar(release)` returns the compiled grammar of
  exactly one inventory release, or `null` when the release is
  pending or unknown. There is no fallback.
- `unversionedParserGrammar()` returns the unversioned LANG81
  grammar.
- `supportedReleases` lists every release with a compiled table, in
  inventory order; `perlInventory` lists every row as
  `(release, grammar_stage)`; `grammarClass(release)` names the
  deduplicated module holding a release's table.
- `maxRuleDepth` (96) caps `GrammarParser` recursion: deep nesting
  fails cleanly instead of overflowing the stack.

## Deliberate divergences from the reference

- Failures throw instead of returning `Result`: [parsePerl] throws
  [LexerError] when the source does not lex and [GrammarParseError]
  on syntax errors or depth-cap trips (the reference wraps both in
  a `'Perl parse failed: …'` string; Dart lanes propagate the
  structured errors instead).
