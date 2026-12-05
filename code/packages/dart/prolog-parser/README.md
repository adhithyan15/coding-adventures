# coding_adventures_prolog_parser (Dart)

Grammar-driven ISO Prolog parser with AST lowering to logic terms. The
Dart lane of the Rust `prolog-parser` crate — the canonical `iso.grammar`
plus clause/query collection over the in-lane `logic-core` terms.

```dart
import 'package:coding_adventures_prolog_parser/prolog_parser.dart';

final items = collectClausesAndQueries(parseIsoProlog('father(homer, bart).'));
print((items[0] as FactItem).term); // father(homer, bart)
```

## API

- `createIsoPrologParser(source)` builds the grammar parser (recursion
  capped at `maxRuleDepth = 180`); `parseIsoProlog(source)` returns the
  `program` AST, throwing `StateError` with the reference panic text;
  `tryParseIsoProlog(source)` throws the engine errors instead.
- `astToTerm(node, varMap)` / `lowerTerm` lower term-rooted AST nodes to
  `logic-core` terms (cons-cell lists, shared clause-local variables,
  fresh anonymous variables, `'\+'(G)` negation, `=`/`\=` equality).
- `collectClausesAndQueries(program)` returns one `ProgramItem`
  (`FactItem`/`RuleItem`/`QueryItem`/`ProbabilisticFactItem`/
  `ProbabilisticRuleItem`) per statement, each with a fresh variable map.

## Deliberate divergences from the reference

- Failures throw instead of returning `Result`: the engine's
  `GrammarParseError`/`LexerError` from `tryParseIsoProlog`, `StateError`
  with the exact panic text from `parseIsoProlog`.
- Token effective names come from `Token.type` directly: the Dart lexer
  carries grammar rule names in `type`, where the reference pairs
  `Name` with `type_name`.
- `ProgramItem` variants implement `==`/`hashCode` (the reference
  derives only `PartialEq`, which Dart pairs with hashing).

## Validation

- **Unit** (`test/prolog_parser_test.dart`): all 13 reference tests,
  mirrored test-for-test.
- **Extras** (`test/extras_test.dart`): every lowering shape (anonymous
  vars, strings, empty lists, equality, groupings, NAF, cut, ProbLog,
  DCG), synthetic-AST defensive arms, value semantics, error paths.
- **Property** (`test/properties_test.dart`): 6 seeded properties over
  the in-lane `pbt` package — determinism, statement counts, variable
  identity, list shapes, NAF shapes.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration hostile campaign
  over the in-lane `fuzz` package; only engine errors escape, and
  successful parses collect deterministically.
- **Coverage**: 100% lines, branches, and functions.
