# coding_adventures_ruby_parser (Dart)

Ruby parser: the legacy hand-written-lexer frontend plus the LANG84
release-selected frontend, driven by compiled `ruby.grammar`
grammars. The Dart lane of the Rust `ruby-parser` crate.

```dart
import 'package:coding_adventures_ruby_parser/ruby_parser.dart';

final ast = parseRuby('x = 1 + 2');
print(ast.ruleName); // program

final rel = parseRubyAt('puts(1)', '3.3.6', const FrontendBudgets());
print('${rel.release} :: ${rel.ast.ruleName}'); // 3.3.6 :: program
```

## API

Legacy (unversioned `ruby.grammar` over the hand-written lexer at
era 3.0):

- `parseRuby(source)` parses to an AST, throwing [StateError] when
  lexing or parsing fails (mirroring the reference panics).
- `tryCreateRubyParser(source)` throws the lexer message [String];
  `createRubyParser(source)` throws [StateError].
- `defaultRubyEra` (`"3.0"`), `maxRuleDepth` (180, measured).

Release-selected (LANG84 pairs):

- `tokenizeRubyAt(source, release, budgets)` and
  `parseRubyAt(source, release, budgets)` throw [RubyFrontendError]
  (unknown release, missing pair, budget, lex, parse).
- `resolveRubyRelease(release)` resolves `null` to [defaultRelease]
  (`"3.3.6"`); `supportedParserReleases()` lists the five pairs;
  `releaseGrammarClasses(release)` gives the deduplicated
  `(tokens, grammar)` class pair; `releaseParserGrammar(release)`
  gives the compiled table.
- [FrontendBudgets] carries the C5 source/token/depth limits with
  trusted ceilings; [RubyParse] pairs a tree with its release.

## Deliberate divergences from the reference

- `TokenType` is a class of string constants (`Token.type` is a
  `String`), matching the Dart `lexer` package; the reference uses
  an enum. Grammar-lexed tokens carry the rule name in `type`
  (rather than `Name` + `type_name`); matching uses the effective
  name, so behavior is identical.
- `Token` has no `cv` field (always `None`/unset in every lexer
  flow).
- The `?` operator on `Result` becomes throws: [RubyFrontendError]
  variants carry the exact reference `Display` strings.
- Engine panics become [StateError] with the exact panic text.
- Refusal and unexpected-sequence diagnostics are payload-blind
  (`Token is not supported in this mode by this grammar.`,
  `Unexpected sequence.`) per the Dart lexer's Standing Rule #20;
  the reference echoes the token key/value/mode/character.
- Depth-exceeded is detected by the engine's two message shapes
  (dedicated message + backtracked furthest-failure marker); the
  reference uses a structural flag the Dart engine does not expose.
- `usize::MAX` budgets in tests are `9223372036854775807`
  (max int64); the reference's hostile child-process runner is
  folded into in-process tests (Dart raises catchable errors
  instead of aborting).
- The differential reference pipeline, Ripper fixtures, and
  `releases.csv` + pair files are vendored under `test/fixtures/`
  (`tool/regen_fixtures.dart` regenerates them): lane tests never
  read outside the package.
- The release-ID echo (`escape_debug` + `{:?}` quoting) is
  probe-verified byte-identical to Rust over every scalar via an
  embedded 911-range table (full fidelity, no documented
  divergence).
- `unversionedParserGrammar()` is exported as test-support surface
  (mirrors the in-crate access the reference tests enjoy).
