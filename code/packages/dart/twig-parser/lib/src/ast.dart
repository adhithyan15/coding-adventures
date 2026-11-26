/// The typed Twig AST: [Program], [Form], [Expr], and friends.
///
/// A parse produces a [Program] — a flat list of top-level forms plus
/// optional module metadata. Everything carries 1-based source
/// positions straight through, so downstream error messages can point
/// at the offending span.
library;

/// A whole parsed Twig file.
final class Program {
  const Program({this.forms = const [], this.moduleInfo});

  /// The top-level forms in source order — definitions and bare
  /// expressions.
  final List<Form> forms;

  /// Module metadata if the file opened with a `(module …)` form.
  final ModuleInfo? moduleInfo;

  @override
  bool operator ==(Object other) =>
      other is Program &&
      _listsEqual(other.forms, forms) &&
      other.moduleInfo == moduleInfo;

  @override
  int get hashCode => Object.hash(Object.hashAll(forms), moduleInfo);

  @override
  String toString() => 'Program($forms, $moduleInfo)';
}

/// Metadata from a `(module name { export/import/typed clauses })`
/// declaration: the module's name, typed-mode flag, and
/// export/import symbol lists.
final class ModuleInfo {
  const ModuleInfo(
      {required this.name,
      this.typedMode,
      this.exports = const [],
      this.imports = const []});

  /// The module name.
  final String name;

  /// The typed mode (`strict` / `lenient` / `off`), if declared.
  final TypedMode? typedMode;

  /// Names listed in `(export …)` clauses, in order (duplicates kept:
  /// dedup is a later pass's job).
  final List<String> exports;

  /// Names listed in `(import …)` clauses, in order.
  final List<String> imports;

  @override
  bool operator ==(Object other) =>
      other is ModuleInfo &&
      other.name == name &&
      other.typedMode == typedMode &&
      _listsEqual(other.exports, exports) &&
      _listsEqual(other.imports, imports);

  @override
  int get hashCode => Object.hash(
      name, typedMode, Object.hashAll(exports), Object.hashAll(imports));

  @override
  String toString() => 'ModuleInfo($name, $typedMode, $exports, $imports)';
}

/// Enforcement mode, mirroring [TypedModeDecl] in type-declarations.
enum TypedMode {
  /// Type-check results are advisory only; compilation always proceeds.
  off,

  /// Type errors are warnings.
  lenient,

  /// Type errors block compilation.
  strict,
}

/// One top-level form: a definition or a bare expression.
///
/// The declaration payloads (`Define`, `TypeAlias`, `RecordDef`,
/// `UnionDef`) occur only at top level, so they extend [Form]
/// directly. Only [ExprForm] wraps: an [Expr] is its own hierarchy
/// that merely *sits* at top level here.
sealed class Form {
  const Form();
}

/// A bare top-level expression.
final class ExprForm extends Form {
  const ExprForm(this.expr);

  final Expr expr;

  @override
  bool operator ==(Object other) => other is ExprForm && other.expr == expr;

  @override
  int get hashCode => expr.hashCode;

  @override
  String toString() => 'ExprForm($expr)';
}

/// `(define name expr)` or `(define (name args) body)`.
///
/// Multi-expression function bodies desugar to an implicit `begin`;
/// single-expression defines keep the body as-is.
final class Define extends Form {
  const Define(
      {required this.name,
      this.typeAnnotation,
      required this.expr,
      required this.line,
      required this.column});

  final String name;
  final TypeAnnotation? typeAnnotation;
  final Expr expr;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is Define &&
      other.name == name &&
      other.typeAnnotation == typeAnnotation &&
      other.expr == expr &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(name, typeAnnotation, expr, line, column);

  @override
  String toString() => 'Define($name, $typeAnnotation, $expr)';
}

/// `(type Name type-expr)` — a named type alias.
final class TypeAlias extends Form {
  const TypeAlias(
      {required this.name,
      required this.expr,
      required this.line,
      required this.column});

  final String name;
  final TypeExpr expr;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is TypeAlias &&
      other.name == name &&
      other.expr == expr &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(name, expr, line, column);

  @override
  String toString() => 'TypeAlias($name, $expr)';
}

/// One field of a record or union variant: `(name : type)`.
final class RecordField {
  const RecordField({required this.name, required this.typeAnnotation});

  final String name;
  final TypeAnnotation typeAnnotation;

  @override
  bool operator ==(Object other) =>
      other is RecordField &&
      other.name == name &&
      other.typeAnnotation == typeAnnotation;

  @override
  int get hashCode => Object.hash(name, typeAnnotation);

  @override
  String toString() => 'RecordField($name, $typeAnnotation)';
}

/// `(record Name fields)` — a nominal product type.
final class RecordDef extends Form {
  const RecordDef(
      {required this.name,
      this.fields = const [],
      required this.line,
      required this.column});

  final String name;
  final List<RecordField> fields;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is RecordDef &&
      other.name == name &&
      _listsEqual(other.fields, fields) &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(name, Object.hashAll(fields), line, column);

  @override
  String toString() => 'RecordDef($name, $fields)';
}

/// One variant of a union: `(Name fields)`.
final class UnionVariant {
  const UnionVariant({required this.name, this.fields = const []});

  /// Variant constructor name (e.g., `"Circle"`), NOT a type name.
  final String name;

  /// Payload fields carried by this variant.
  final List<RecordField> fields;

  @override
  bool operator ==(Object other) =>
      other is UnionVariant &&
      other.name == name &&
      _listsEqual(other.fields, fields);

  @override
  int get hashCode => Object.hash(name, Object.hashAll(fields));

  @override
  String toString() => 'UnionVariant($name, $fields)';
}

/// `(union Name variants)` — a nominal sum type.
final class UnionDef extends Form {
  const UnionDef(
      {required this.name,
      this.variants = const [],
      required this.line,
      required this.column});

  final String name;
  final List<UnionVariant> variants;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is UnionDef &&
      other.name == name &&
      _listsEqual(other.variants, variants) &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(name, Object.hashAll(variants), line, column);

  @override
  String toString() => 'UnionDef($name, $variants)';
}

/// A type-level s-expression: a bare name, a bare integer, or a
/// parenthesised list of nested type expressions.
///
/// `TypeList` deliberately does NOT enforce that the first element is
/// a known head — `(Int 0 128)` and `(List Int)` are both `List`s of
/// sub-expressions here; semantic interpretation happens later.
sealed class TypeExpr {
  const TypeExpr();
}

/// A bare name in type position (`int`, `Int`, `MyType`).
final class TypeName extends TypeExpr {
  const TypeName(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is TypeName && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => 'TypeName($name)';
}

/// A bare integer in type position (a bound, an arity, a tag value).
///
/// Parsed as i64; out-of-range literals are a parse error, not a wrap.
final class TypeInt extends TypeExpr {
  const TypeInt(this.value);

  final int value;

  @override
  bool operator ==(Object other) => other is TypeInt && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'TypeInt($value)';
}

/// A parenthesised list of nested type expressions.
final class TypeList extends TypeExpr {
  const TypeList([this.items = const []]);

  final List<TypeExpr> items;

  @override
  bool operator ==(Object other) =>
      other is TypeList && _listsEqual(other.items, items);

  @override
  int get hashCode => Object.hashAll(items);

  @override
  String toString() => 'TypeList($items)';
}

/// A LANG23 v1 type annotation: what the type checker actually
/// consumes.
///
/// Anything richer than the three recognised shapes is preserved
/// verbatim as [OpaqueType] for a later pass.
sealed class TypeAnnotation {
  const TypeAnnotation();
}

/// The `int` annotation — unbounded mathematical integers.
final class UnrefinedInt extends TypeAnnotation {
  const UnrefinedInt();

  @override
  bool operator ==(Object other) => other is UnrefinedInt;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'UnrefinedInt()';
}

/// The `bool` annotation.
final class UnrefinedBool extends TypeAnnotation {
  const UnrefinedBool();

  @override
  bool operator ==(Object other) => other is UnrefinedBool;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'UnrefinedBool()';
}

/// The `any` annotation (explicit opt-out).
final class AnyType extends TypeAnnotation {
  const AnyType();

  @override
  bool operator ==(Object other) => other is AnyType;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'AnyType()';
}

/// `(Int lo hi)` — integers in the closed range `[lo, hi]`.
/// Bounds are 128-bit (the reference uses i128).
final class RangeInt extends TypeAnnotation {
  const RangeInt({required this.lo, required this.hi});

  final BigInt lo;
  final BigInt hi;

  @override
  bool operator ==(Object other) =>
      other is RangeInt && other.lo == lo && other.hi == hi;

  @override
  int get hashCode => Object.hash(lo, hi);

  @override
  String toString() => 'RangeInt($lo, $hi)';
}

/// `(Member int (v0 v1 …))` — integers restricted to an explicit
/// finite set.
final class MembershipInt extends TypeAnnotation {
  const MembershipInt({this.values = const []});

  final List<BigInt> values;

  @override
  bool operator ==(Object other) =>
      other is MembershipInt && _listsEqual(other.values, values);

  @override
  int get hashCode => Object.hashAll(values);

  @override
  String toString() => 'MembershipInt($values)';
}

/// Any other compound form, preserved verbatim for a later pass.
final class OpaqueType extends TypeAnnotation {
  const OpaqueType(this.expr);

  final TypeExpr expr;

  @override
  bool operator ==(Object other) => other is OpaqueType && other.expr == expr;

  @override
  int get hashCode => expr.hashCode;

  @override
  String toString() => 'OpaqueType($expr)';
}

/// One expression. Variants are flat (payload merged in) rather than
/// wrapped, since the reference's `Expr::X(payload)` split is pure
/// ceremony — except [Match], whose name shadows `dart:core`'s
/// `Match` within this library (documented; no regex is used here).
sealed class Expr {
  const Expr();
}

/// An integer literal.
final class IntLit extends Expr {
  const IntLit({required this.value, required this.line, required this.column});

  final int value;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is IntLit &&
      other.value == value &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(value, line, column);

  @override
  String toString() => 'IntLit($value)';
}

/// A boolean literal.
final class BoolLit extends Expr {
  const BoolLit(
      {required this.value, required this.line, required this.column});

  final bool value;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is BoolLit &&
      other.value == value &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(value, line, column);

  @override
  String toString() => 'BoolLit($value)';
}

/// The empty list.
final class NilLit extends Expr {
  const NilLit({required this.line, required this.column});

  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is NilLit && other.line == line && other.column == column;

  @override
  int get hashCode => Object.hash(line, column);

  @override
  String toString() => 'NilLit()';
}

/// A double-quoted string literal (escapes already decoded).
final class StrLit extends Expr {
  const StrLit({required this.value, required this.line, required this.column});

  final String value;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is StrLit &&
      other.value == value &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(value, line, column);

  @override
  String toString() => 'StrLit($value)';
}

/// A symbol literal, from either `'foo` or `(quote foo)`.
final class SymLit extends Expr {
  const SymLit({required this.name, required this.line, required this.column});

  final String name;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is SymLit &&
      other.name == name &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(name, line, column);

  @override
  String toString() => 'SymLit($name)';
}

/// A variable reference.
final class VarRef extends Expr {
  const VarRef({required this.name, required this.line, required this.column});

  final String name;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is VarRef &&
      other.name == name &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(name, line, column);

  @override
  String toString() => 'VarRef($name)';
}

/// `(lambda (params) body+)`.
final class Lambda extends Expr {
  const Lambda(
      {this.params = const [],
      this.paramAnnotations = const [],
      this.returnAnnotation,
      this.body = const [],
      required this.line,
      required this.column});

  final List<String> params;

  /// Per-parameter annotations, aligned 1:1 with [params]; `None`
  /// entries mean "no annotation written".
  final List<TypeAnnotation?> paramAnnotations;
  final TypeAnnotation? returnAnnotation;
  final List<Expr> body;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is Lambda &&
      _listsEqual(other.params, params) &&
      _listsEqual(other.paramAnnotations, paramAnnotations) &&
      other.returnAnnotation == returnAnnotation &&
      _listsEqual(other.body, body) &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(
      Object.hashAll(params),
      Object.hashAll(paramAnnotations),
      returnAnnotation,
      Object.hashAll(body),
      line,
      column);

  @override
  String toString() => 'Lambda($params, $body)';
}

/// `(if cond then else)`.
final class If extends Expr {
  const If(
      {required this.cond,
      required this.thenBranch,
      required this.elseBranch,
      required this.line,
      required this.column});

  final Expr cond;
  final Expr thenBranch;
  final Expr elseBranch;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is If &&
      other.cond == cond &&
      other.thenBranch == thenBranch &&
      other.elseBranch == elseBranch &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(cond, thenBranch, elseBranch, line, column);

  @override
  String toString() => 'If($cond, $thenBranch, $elseBranch)';
}

/// `(fn arg0 arg1 …)`.
final class Apply extends Expr {
  const Apply(
      {required this.fnExpr,
      this.args = const [],
      required this.line,
      required this.column});

  final Expr fnExpr;
  final List<Expr> args;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is Apply &&
      other.fnExpr == fnExpr &&
      _listsEqual(other.args, args) &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(fnExpr, Object.hashAll(args), line, column);

  @override
  String toString() => 'Apply($fnExpr, $args)';
}

/// `(let ((x e1) …) body+)` — parallel bindings.
final class Let extends Expr {
  const Let(
      {this.bindings = const [],
      this.body = const [],
      required this.line,
      required this.column});

  final List<(String, Expr)> bindings;
  final List<Expr> body;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is Let &&
      _listsEqual(other.bindings, bindings) &&
      _listsEqual(other.body, body) &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode =>
      Object.hash(Object.hashAll(bindings), Object.hashAll(body), line, column);

  @override
  String toString() => 'Let($bindings, $body)';
}

/// `(let* ((x e1) …) body+)` — sequential bindings.
final class LetStar extends Expr {
  const LetStar(
      {this.bindings = const [],
      this.body = const [],
      required this.line,
      required this.column});

  final List<(String, Expr)> bindings;
  final List<Expr> body;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is LetStar &&
      _listsEqual(other.bindings, bindings) &&
      _listsEqual(other.body, body) &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode =>
      Object.hash(Object.hashAll(bindings), Object.hashAll(body), line, column);

  @override
  String toString() => 'LetStar($bindings, $body)';
}

/// `(begin e+)` — evaluate in order, yield the last.
final class Begin extends Expr {
  const Begin(
      {this.exprs = const [], required this.line, required this.column});

  final List<Expr> exprs;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is Begin &&
      _listsEqual(other.exprs, exprs) &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(Object.hashAll(exprs), line, column);

  @override
  String toString() => 'Begin($exprs)';
}

/// `(match scrutinee arm+)`.
final class Match extends Expr {
  const Match(
      {required this.scrutinee,
      this.arms = const [],
      required this.line,
      required this.column});

  final Expr scrutinee;
  final List<MatchArm> arms;
  final int line;
  final int column;

  @override
  bool operator ==(Object other) =>
      other is Match &&
      other.scrutinee == scrutinee &&
      _listsEqual(other.arms, arms) &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode =>
      Object.hash(scrutinee, Object.hashAll(arms), line, column);

  @override
  String toString() => 'Match($scrutinee, $arms)';
}

/// One match arm: `(pattern body+)`.
final class MatchArm {
  const MatchArm({required this.pat, this.body = const []});

  final MatchPat pat;
  final List<Expr> body;

  @override
  bool operator ==(Object other) =>
      other is MatchArm && other.pat == pat && _listsEqual(other.body, body);

  @override
  int get hashCode => Object.hash(pat, Object.hashAll(body));

  @override
  String toString() => 'MatchArm($pat, $body)';
}

/// A match pattern: `_`, a binding, or a variant destructure.
sealed class MatchPat {
  const MatchPat();
}

/// `_` — matches anything, binds nothing.
final class WildcardPat extends MatchPat {
  const WildcardPat();

  @override
  bool operator ==(Object other) => other is WildcardPat;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'WildcardPat()';
}

/// A bare name — binds the whole value.
final class BindingPat extends MatchPat {
  const BindingPat(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is BindingPat && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => 'BindingPat($name)';
}

/// `(Variant b1 b2 …)` — matches the variant, binds the fields.
final class VariantPat extends MatchPat {
  const VariantPat({required this.name, this.bindings = const []});

  final String name;
  final List<String> bindings;

  @override
  bool operator ==(Object other) =>
      other is VariantPat &&
      other.name == name &&
      _listsEqual(other.bindings, bindings);

  @override
  int get hashCode => Object.hash(name, Object.hashAll(bindings));

  @override
  String toString() => 'VariantPat($name, $bindings)';
}

bool _listsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
