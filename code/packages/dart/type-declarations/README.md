# coding_adventures_type_declarations (Dart)

Language-agnostic type declaration format (`.d.ts` style). The Dart
lane of the Rust `type-declarations` crate: any parser can emit a
`TypeDeclarations` alongside its language-specific AST to drive
generic type inference.

```dart
import 'package:coding_adventures_type_declarations/type_declarations.dart';

final decls = TypeDeclarations('twig');
decls.namedTypes['Nat'] = const AliasDecl(target: IntKind());
print(decls.resolve(const NamedKind('Nat')));
// IntKind()
```

## API

- `TypeDeclarations(language)` holds `namedTypes`, `globals`, and
  the optional `typedMode`; `resolve` follows alias chains with a
  depth guard (cycles yield `AnyKind`), and `unionVariants` lists a
  union's variant names.
- `KindDecl` is the sealed base kind (`IntKind`, `BoolKind`,
  `NilKind`, `SymbolKind`, `StrKind`, `ListKind`, `NamedKind`,
  `FunctionKind`, `AnyKind`) with `toIirHint()` and
  `isConcreteHint()`.
- `NamedTypeDecl` (`RecordDecl`, `UnionDecl`, `AliasDecl`),
  `FieldDecl`, `VariantDecl`, and `TypedModeDecl` mirror the
  reference one-to-one.
- `AnnotatedNode` / `AnnotatedChild` (`NodeChild`, `TokenChild`)
  carry inferred kinds over a grammar-shaped tree.

## Deliberate divergences from the reference

- Variant names carry a `Kind`/`Decl` suffix (`IntKind`,
  `RecordDecl`, …): bare `Int`, `Bool`, `List`, and `Record` would
  collide with (or shadow confusingly) `dart:core` types. The suffix
  matches the crate's own `KindDecl`/`FieldDecl` convention.
- `resolve` is iterative rather than recursive, with identical
  observable semantics (33 advances max, then `AnyKind`).
