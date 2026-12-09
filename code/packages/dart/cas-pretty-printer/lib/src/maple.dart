/// Maple dialect.
///
/// Surface syntax differences from MACSYMA:
///
/// - Not-equal is `<>` (not `#`).
///
/// Everything else (arithmetic, sugar, brackets, precedence) is
/// shared with MACSYMA.
library;

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';

import 'dialect.dart';
import 'macsyma.dart';

/// Maple dialect.
///
/// Use `MapleDialect()` when passing to [pretty].
class MapleDialect implements Dialect {
  const MapleDialect();

  @override
  String name() => 'maple';

  // ---- numeric formatting ------------------------------------------------
  // Identical to MACSYMA.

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
  // Override the one spelling that differs from MACSYMA defaults;
  // delegate everything else to the shared table.

  @override
  String? binaryOp(String headName) {
    // Maple uses `<>` for not-equal.
    if (headName == 'NotEqual') {
      return ' <> ';
    }
    return defaultBinaryOp(headName);
  }

  @override
  String? unaryOp(String headName) => defaultUnaryOp(headName);

  @override
  String functionName(String headName) => defaultFunctionName(headName);

  // ---- containers --------------------------------------------------------
  // Square-bracket lists, paren calls — same as MACSYMA.

  @override
  (String, String) listBrackets() => ('[', ']');

  @override
  (String, String) callBrackets() => ('(', ')');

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
