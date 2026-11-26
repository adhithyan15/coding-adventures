# coding_adventures_javascript_ast (Dart)

Backend-agnostic JavaScript AST with an ESTree-compatible JSON wire
format. The Dart lane of the Rust `javascript-ast` crate.

```dart
import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';

final program = Program(
  version: EsVersion.es2025,
  sourceType: SourceType.script,
  body: [
    StatementItem(Statement.returnStatement(
        ReturnStatement(argument: NumericLiteral(value: 1, raw: '1')))),
  ],
);
print(program.toJsonString());
// {"version":"es2025","sourceType":"Script","body":[{"type":"ReturnStatement","argument":{"type":"NumericLiteral","value":1.0,"raw":"1"}}]}
```

## API

- `Program` / `ProgramItem` (`StatementItem` / `DeclarationItem`)
  with `EsVersion` + `SourceType` and `Program.traced` /
  `Program.untraced` / `withBody` constructors.
- `Expression`, `Statement` (+ `TaggedStatement`), `Declaration`
  sealed hierarchies with every payload struct and operator enum.
- `toJson` / `toJsonString` / `fromJson` / `fromJsonString`
  following the ESTree wire shape (untagged unions included);
  every `fromJson` failure throws `AstFormatException`.
- `eqIgnoringCv` on every node: structural equality without
  provenance identity (NaN unequal to itself, +0 unequal to -0).
- `disposeProgram` consumes a program; see below.

## Deliberate divergences from the reference

- `dispose_program` is a documented no-op: Rust needs an explicit
  iterative walk because derived drop recurses; Dart's tracing
  collector reclaims the unreferenced tree without recursion. The
  function exists so the call graph ports 1:1.
- `EqIgnoringCv` is per-node `eqIgnoringCv` methods plus shared
  `eqList`/`eqOpt` helpers, not a generic trait: Dart cannot
  express Rust's blanket dispatch, and an interface would add
  ceremony without enforcement.
- The `binding_identifier_mut` / `default_value_mut` twins are
  omitted: Dart nodes are immutable value types, so passes rebuild
  instead of mutating (matching the reference's own invariant 3).
- The deprecated `MemberProperty` alias is omitted (deprecated
  upstream, no callers).
- Deserialization errors surface as `AstFormatException` (wrapping
  the version error too), mirroring serde's single error type.
- `fromJson` enforces a nesting budget (`maxJsonDepth`, 512
  factory calls ≈ 170–250 AST levels): deeper or cyclic input
  fails closed instead of overflowing the stack. The reference
  gets this from serde_json's own 128-level recursion limit; Dart
  has no equivalent, so the lane counts explicitly. The budget
  sits 8× below `hashCode`'s ~4k overflow floor, so every
  parseable tree is safely hashable, comparable, and serializable.
- Non-finite JSON numbers are refused at decode (`reqDouble`
  requires `isFinite`): serde_json can never emit them, and
  accepting would only move the failure to `toJsonString` as an
  undocumented error.
- Error messages render hostile values bounded
  (`object(n keys)` / truncated strings), never interpolated raw.
