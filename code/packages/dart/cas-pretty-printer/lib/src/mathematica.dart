/// Mathematica dialect.
///
/// Surface syntax differences from MACSYMA:
///
/// - Function calls use square brackets: `Sin[x]`, `D[f, x]`.
/// - Lists use curly braces: `{1, 2, 3}`.
/// - Function names keep the IR's CamelCase exactly: `Sin`, `Cos`, `Limit`.
/// - Equality is `==` (not `=`).
/// - Not-equal is `!=` (not `#`).
/// - Logical `&&` / `||` / `!` rather than `and` / `or` / `not `.
///
/// Arithmetic surface sugar (Neg, Sub, Div) is shared with MACSYMA via
/// [macsymaSugar].
library;

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';

import 'dialect.dart';
import 'macsyma.dart';

/// Mathematica dialect.
///
/// Use `MathematicaDialect()` when passing to [pretty].
class MathematicaDialect implements Dialect {
  const MathematicaDialect();

  @override
  String name() => 'mathematica';

  // ---- numeric formatting ------------------------------------------------
  // Identical to MACSYMA — Mathematica uses the same decimal notation.

  @override
  String formatInteger(int value) => value.toString();

  @override
  String formatRational(int numer, int denom) => '$numer/$denom';

  /// See [MacsymaDialect.formatFloat] for the float boundary.
  @override
  String formatFloat(double value) => '$value';

  @override
  String formatString(String value) => '"$value"';

  @override
  String formatSymbol(String name) => name;

  // ---- operators ---------------------------------------------------------
  // Override the handful of spellings that differ from MACSYMA defaults;
  // delegate everything else to the shared table.

  @override
  String? binaryOp(String headName) {
    switch (headName) {
      // Mathematica uses `==` for equality and `!=` for not-equal.
      case 'Equal':
        return ' == ';
      case 'NotEqual':
        return ' != ';
      // Mathematica uses `&&` / `||` for logic.
      case 'And':
        return ' && ';
      case 'Or':
        return ' || ';
      default:
        return defaultBinaryOp(headName);
    }
  }

  @override
  String? unaryOp(String headName) {
    switch (headName) {
      // Mathematica uses `!` for logical Not.
      case 'Not':
        return '!';
      default:
        return defaultUnaryOp(headName);
    }
  }

  /// In Mathematica, function names keep the IR's CamelCase exactly:
  /// `Sin`, `Cos`, `D`, `Limit`, … No lowercase aliasing.
  @override
  String functionName(String headName) => headName;

  // ---- containers --------------------------------------------------------

  /// Lists use `{…}` in Mathematica: `{1, 2, 3}`.
  @override
  (String, String) listBrackets() => ('{', '}');

  /// Function calls use `[…]` in Mathematica: `Sin[x]`.
  @override
  (String, String) callBrackets() => ('[', ']');

  // ---- precedence --------------------------------------------------------

  @override
  int precedence(String headName) => defaultPrecedence(headName);

  @override
  bool isRightAssociative(String headName) => headName == 'Pow';

  // ---- sugar -------------------------------------------------------------
  // Re-use MACSYMA sugar for arithmetic (Neg, Sub, Div from Inv).

  @override
  IRNode? trySugar(IRApply node) => macsymaSugar(node);
}
