# coding_adventures_flow_matic_parser (Dart)

FLOW-MATIC parser driven by the compiled `flow_matic.grammar`
grammar. The Dart lane of the Rust `flow-matic-parser` crate — one
language definition (`code/grammars/flow_matic/flow_matic.grammar`)
powers every implementation.

```dart
import 'package:coding_adventures_flow_matic_parser/flow_matic_parser.dart';

final ast = parseFlowMatic('(2) TRANSFER A TO D .\n');
print(ast.ruleName);
// program
```

## API

- `parseFlowMatic(source)` parses into an `ASTNode` rooted at
  `program`.
- `tryParseFlowMatic(source)` is the nullable twin: `null` instead
  of throwing, with idiomatic Dart nullability. Like the
  reference's `Result`-returning `try_parse_flow_matic`, it is fully
  fallible — lexical errors become `null` too.
- `createFlowMaticParser(source)` returns the underlying
  `GrammarParser` with the FLOW-MATIC grammar and the
  recursion-depth guard (`maxRuleDepth` 128, the shared default)
  enabled.
- Lex failures throw the engine's `LexerError`; syntax failures
  throw `GrammarParseError`.

## No recursive shape

Unlike the sibling lanes, this grammar has no rule-reference cycle
at all (`program = {statement} [program_end]` with flat clauses), so
depth cannot grow past a small constant per statement and there is
no nesting boundary to pin. The cap exists purely for
defense-in-depth; breadth (statement count) costs no rule-frame
depth, pinned by test up to 300 statements.

## Deliberate divergences from the reference

- Errors propagate as the structured engine errors instead of
  panicking or a `Result<String>`, and the nullable twin returns
  null instead of `Err(String)`: Dart lanes throw or return null
  (the lexer/parser precedent) rather than stringifying errors.
- The throwing one-shot parses directly instead of delegating
  through the nullable twin, so the structured failure reason
  survives (the reference's panic path stringifies it).
