/// `emitTypeDeclarations` — parser-side type declaration emission.
///
/// Converts a parsed Twig [Program] into a [TypeDeclarations] struct,
/// analogous to TypeScript's `.d.ts` emit step. The result is consumed
/// by the generic `grammar-type-checker` to drive language-agnostic
/// type inference over raw grammar trees.
///
/// ## What gets emitted
///
/// | Twig source form       | Emitted to                                     |
/// |------------------------|------------------------------------------------|
/// | `(type Name expr)`     | `namedTypes["Name"] = Alias { target: kind }` |
/// | `(record Name …)`      | `namedTypes["Name"] = Record { fields }`      |
/// | `(union Name …)`       | `namedTypes["Name"] = Union { variants }`     |
/// | `(define name expr)`   | `globals["name"] = kind_of(expr)`             |
/// | `(module … (typed …))` | `typedMode = …`                               |
///
/// ## Kind mapping
///
/// Twig type names and [TypeAnnotation] variants map to [KindDecl] as
/// follows:
///
/// | Twig type / annotation   | KindDecl            |
/// |--------------------------|---------------------|
/// | `int` / `UnrefinedInt`   | `Int`               |
/// | `bool` / `UnrefinedBool` | `Bool`              |
/// | `str`                    | `Str`               |
/// | `nil`                    | `Nil`               |
/// | `any` / `Any`            | `Any`               |
/// | `RangeInt{..}`           | `Int`               |
/// | `MembershipInt{..}`      | `Int`               |
/// | `Opaque(Name(n))`        | `Named(n)` / resolved |
/// | `(lambda (x y) body)`    | `Function { arity }`|
/// | anything else            | `Any`               |
///
/// Forward references work because `define` globals are seeded into the
/// checker scope *before* the walk — the emitted `TypeDeclarations`
/// captures the final global kind, not an intermediate inference state.
library;

import 'package:coding_adventures_type_declarations/type_declarations.dart';

import 'ast.dart';

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Convert a parsed Twig [Program] into a [TypeDeclarations] struct.
///
/// This is the Twig implementation of the generic "emit declarations
/// from parsed AST" step. Call this immediately after `parseTwig`
/// (or `extractProgram`) to produce the declarations the generic
/// `grammar-type-checker` needs.
///
/// ```dart
/// import 'package:coding_adventures_twig_parser/twig_parser.dart';
///
/// final program =
///     parseTwig('(module mylib (typed strict)) (define x : int 42)');
/// final decls = emitTypeDeclarations(program);
/// assert(decls.globals['x'] == const IntKind());
/// ```
TypeDeclarations emitTypeDeclarations(Program program) {
  // ── 1. Start with an empty TypeDeclarations for "twig". ──────────
  final decls = TypeDeclarations('twig');

  // ── 2. Capture the typed_mode from the optional module declaration.
  final mi = program.moduleInfo;
  if (mi != null) {
    final mode = mi.typedMode;
    if (mode != null) {
      decls.typedMode = twigModeToDecl(mode);
    }
  }

  // ── 3. Collect named type declarations (alias / record / union). ──
  for (final form in program.forms) {
    switch (form) {
      case TypeAlias(:final name, :final expr):
        decls.namedTypes[name] = AliasDecl(target: typeExprToKind(expr));
      case RecordDef(:final name, :final fields):
        decls.namedTypes[name] = RecordDecl(fields: [
          for (final f in fields)
            FieldDecl(name: f.name, kind: annotationToKind(f.typeAnnotation)),
        ]);
      case UnionDef(:final name, :final variants):
        decls.namedTypes[name] = UnionDecl(variants: [
          for (final v in variants)
            VariantDecl(name: v.name, fields: [
              for (final f in v.fields)
                FieldDecl(
                    name: f.name, kind: annotationToKind(f.typeAnnotation)),
            ]),
        ]);
      // Define globals are collected below; expressions are skipped here.
      case Define() || ExprForm():
        break;
    }
  }

  // ── 4. Collect global defines. ────────────────────────────────────
  //
  // Two-pass behaviour: named types are registered above so that a
  // `define` referring to a user-defined record/union type (via its
  // type_annotation) resolves correctly via [NamedKind].
  for (final form in program.forms) {
    if (form is Define) {
      final d = form;
      // Prefer an explicit type_annotation when present.
      final ann = d.typeAnnotation;
      // Fall back to inferring kind from the expression itself.
      final kind = ann != null ? annotationToKind(ann) : exprToKind(d.expr);
      decls.globals[d.name] = kind;
    }
  }

  return decls;
}

// ---------------------------------------------------------------------------
// Conversion helpers — TypedMode → TypedModeDecl
// ---------------------------------------------------------------------------

/// Map a Twig [TypedMode] (from `ast.dart`) to the language-agnostic
/// [TypedModeDecl] (from `type-declarations`).
///
/// The two enums are structurally identical; kept separate so neither
/// package depends on the other's AST.
TypedModeDecl twigModeToDecl(TypedMode mode) => switch (mode) {
      TypedMode.off => TypedModeDecl.off,
      TypedMode.lenient => TypedModeDecl.lenient,
      TypedMode.strict => TypedModeDecl.strict,
    };

// ---------------------------------------------------------------------------
// Conversion helpers — TypeAnnotation → KindDecl
// ---------------------------------------------------------------------------

/// Convert a Twig [TypeAnnotation] to a [KindDecl].
///
/// The LANG23 annotation vocabulary maps cleanly to `KindDecl`;
/// opaque TW05-A expressions are lowered via [typeExprToKind].
///
/// Public-in-src (the reference keeps it crate-visible for its own
/// tests); the barrel re-exports only [emitTypeDeclarations].
KindDecl annotationToKind(TypeAnnotation ann) => switch (ann) {
      // LANG23 base kinds.
      UnrefinedInt() => const IntKind(),
      UnrefinedBool() => const BoolKind(),
      AnyType() => const AnyKind(),
      // Range / membership annotations are still integer-kinded.
      RangeInt() => const IntKind(),
      MembershipInt() => const IntKind(),
      // TW05-A opaque type expression — delegate to the TypeExpr converter.
      OpaqueType(:final expr) => typeExprToKind(expr),
    };

// ---------------------------------------------------------------------------
// Conversion helpers — TypeExpr → KindDecl
// ---------------------------------------------------------------------------

/// Convert a Twig [TypeExpr] to a [KindDecl].
///
/// This is a best-effort conversion: complex type expressions
/// (dependent types, higher-kinded types) fall back to [AnyKind].
/// Refinements are intentionally erased here — the IIR refinement
/// pass handles them.
///
/// ## Mapping table
///
/// | TypeExpr                           | KindDecl              |
/// |------------------------------------|-----------------------|
/// | `Name("int")` / `Name("Int")`      | `Int`                 |
/// | `Name("bool")` / `Name("Bool")`    | `Bool`                |
/// | `Name("str")` / `Name("Str")`      | `Str`                 |
/// | `Name("nil")`                      | `Nil`                 |
/// | `Name("any")` / `Name("Any")`      | `Any`                 |
/// | `Name("sym")` / `Name("Symbol")`   | `Symbol`              |
/// | `Name(other)`                      | `Named(other)`        |
/// | `Int(_)`                           | `Int`                 |
/// | `List([Name("fn"), params, ...])`  | `Function { arity }`  |
/// | `List([Name("Int"), _, _])`        | `Int` (range form)    |
/// | `List([Name("Member"), _, _])`     | `Int` (membership)    |
/// | anything else                      | `Any`                 |
///
/// Public-in-src (the reference keeps it private; its in-crate tests
/// reach it); the barrel re-exports only [emitTypeDeclarations].
KindDecl typeExprToKind(TypeExpr te) => switch (te) {
      // ── Bare name → map standard Twig kind names. ────────────────
      TypeName(:final name) => switch (name) {
          'int' || 'Int' => const IntKind(),
          'bool' || 'Bool' => const BoolKind(),
          'str' || 'Str' || 'string' || 'String' => const StrKind(),
          'nil' || 'Nil' => const NilKind(),
          'any' || 'Any' || '_' => const AnyKind(),
          'sym' || 'Symbol' || 'symbol' => const SymbolKind(),
          // User-defined named type (record, union, or alias resolved
          // later by TypeDeclarations.resolve).
          _ => NamedKind(name),
        },

      // ── Integer literal in type position → Int. ──────────────────
      // (Rare, but valid in dependent types like `(Index 0)`.)
      TypeInt() => const IntKind(),

      // ── Parenthesised list: dispatch on the head element. ───────
      TypeList(:final items) => switch (items) {
          // `(fn (params…) body)` — function type. Arity is the number
          // of items in the parameter list (second element of the list).
          [TypeName(name: 'fn'), TypeList(items: final params), ...] =>
            FunctionKind(arity: params.length),

          // `(Int lo hi)` — integer range annotation.
          [TypeName(name: 'Int'), _, _] => const IntKind(),

          // `(Member int (v0 v1 …))` — integer membership.
          [TypeName(name: 'Member'), TypeName(:final name), _]
              when name == 'int' || name == 'Int' =>
            const IntKind(),

          // Head is a known bare name — rare, but forward-compatible.
          [final TypeName head] => typeExprToKind(head),

          // Anything else (dependent types, parametric types, …) is
          // too complex to resolve statically here; fall back to Any.
          _ => const AnyKind(),
        },
    };

// ---------------------------------------------------------------------------
// Conversion helpers — Expr → KindDecl
// ---------------------------------------------------------------------------

/// Infer the [KindDecl] of a Twig [Expr] without a scope.
///
/// This is a shallow, structural inference used only to populate the
/// `globals` map. It does not walk into subexpressions — the generic
/// `grammar-type-checker` handles that during the full type-check pass.
///
/// Lambdas contribute `Function { arity }` because the arity is always
/// statically known. Everything else that can't be determined
/// structurally falls back to `Any` — the checker will refine it.
///
/// Example: `(define (f x y) (+ x y))` desugars to
/// `(define f (lambda (x y) …))` — arity = 2.
///
/// Public-in-src (the reference keeps it private; its in-crate tests
/// reach it); the barrel re-exports only [emitTypeDeclarations].
KindDecl exprToKind(Expr expr) => switch (expr) {
      // ── Literals: directly known. ────────────────────────────────
      IntLit() => const IntKind(),
      BoolLit() => const BoolKind(),
      NilLit() => const NilKind(),
      SymLit() => const SymbolKind(),
      // String literals are always Str.
      StrLit() => const StrKind(),

      // ── Lambda: arity known from parameter list. ─────────────────
      Lambda(:final params) => FunctionKind(arity: params.length),

      // ── Compound expressions: fall back to Any. ──────────────────
      //
      // VarRef: the referenced name's kind is resolved during the check
      // pass, not here. Apply/If/Let/LetStar/Begin/Match: the return
      // kind depends on runtime values; grammar-type-checker infers it.
      VarRef() ||
      Apply() ||
      If() ||
      Let() ||
      // let* has the same fallback as let — runtime-dependent.
      LetStar() ||
      Begin() ||
      Match() =>
        const AnyKind(),
    };
