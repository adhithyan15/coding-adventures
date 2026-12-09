/// Always-prefix Lisp dialect — every node renders as `(Head args…)`.
/// Useful for debugging the IR tree shape itself: no sugar, no infix
/// operators, no precedence — what you see is the raw tree.
library;

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';

import 'dialect.dart';

/// Lisp/prefix dialect — no sugar, no infix operators.
///
/// Using `pretty(node, LispDialect())` routes every [IRApply] through the
/// walker's function-call path, producing space-separated Lisp-style output.
/// For a fully isolated Lisp renderer that ignores registered head
/// formatters, prefer the [formatLisp] function instead.
class LispDialect implements Dialect {
  const LispDialect();

  @override
  String name() => 'lisp';

  @override
  String formatInteger(int value) => value.toString();

  @override
  String formatRational(int numer, int denom) => '$numer/$denom';

  @override
  String formatFloat(double value) => '$value';

  @override
  String formatString(String value) => '"$value"';

  @override
  String formatSymbol(String name) => name;

  /// No binary operators — every head falls through to function-call form.
  @override
  String? binaryOp(String headName) => null;

  /// No unary operators — every head falls through to function-call form.
  @override
  String? unaryOp(String headName) => null;

  /// Function names are kept as-is (CamelCase head names).
  @override
  String functionName(String headName) => headName;

  /// Lists are rendered as `(List a b c)` — same prefix form as everything
  /// else in the Lisp dialect.
  @override
  (String, String) listBrackets() => ('(', ')');

  /// Function calls use Lisp-style space-separated args inside `(…)`.
  @override
  (String, String) callBrackets() => ('(', ')');

  @override
  int precedence(String headName) => defaultPrecedence(headName);

  @override
  bool isRightAssociative(String headName) => false;

  /// No sugar — we want to see the raw IR tree.
  @override
  IRNode? trySugar(IRApply node) => null;
}

/// Format [node] as an always-prefix S-expression.
///
/// This function bypasses the walker entirely — no sugar, no registered
/// head formatters, no precedence. Every [IRApply] becomes
/// `(Head arg1 arg2 …)`.
///
/// Prefer this over `pretty(node, LispDialect())` when you want a
/// completely isolated debug representation.
String formatLisp(IRNode node) {
  switch (node) {
    // Leaf nodes — rendered the same way in every dialect.
    case IntegerNode(:final value):
      return value.toString();
    case RationalNode(:final numer, :final denom):
      return '$numer/$denom';
    case FloatNode(:final value):
      return '$value';
    case StrNode(:final value):
      return '"$value"';
    case SymbolNode(:final name):
      return name;
    // Compound: `(Head arg1 arg2 …)` or just `(Head)` for 0-arg nodes.
    case ApplyNode(:final apply):
      final headText = formatLisp(apply.head);
      if (apply.args.isEmpty) {
        return '($headText)';
      }
      final argsText = apply.args.map(formatLisp).join(' ');
      return '($headText $argsText)';
  }
}
