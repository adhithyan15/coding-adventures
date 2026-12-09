/// The [`Dialect`] trait: every knob the walker consults, plus the
/// shared default tables most dialects delegate to.
library;

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';

// Precedence levels (higher binds tighter). Shared across most
// dialects; individual dialects override the entries they need.
const int precOr = 10;
const int precAnd = 20;
const int precNot = 25;
const int precCmp = 30;
const int precAdd = 40;
const int precMul = 50;
const int precNeg = 55;
const int precPow = 60;
const int precCall = 70;
const int precAtom = 100;

/// Return the infix operator string for [headName], or null to fall
/// through to function-call form.
///
/// This is the canonical table shared by MACSYMA, Maple, and (mostly)
/// Mathematica. Individual dialects override the entries they need.
String? defaultBinaryOp(String headName) {
  switch (headName) {
    case 'Add':
      return ' + ';
    case 'Sub':
      return ' - ';
    case 'Mul':
      return '*';
    case 'Div':
      return '/';
    case 'Pow':
      return '^';
    case 'Or':
      return ' or ';
    case 'And':
      return ' and ';
    case 'Equal':
      return ' = ';
    case 'NotEqual':
      return ' # ';
    case 'Less':
      return ' < ';
    case 'Greater':
      return ' > ';
    case 'LessEqual':
      return ' <= ';
    case 'GreaterEqual':
      return ' >= ';
    default:
      return null;
  }
}

/// Return the prefix operator string for [headName], or null.
///
/// Default table: `"Neg"` → `"-"`, `"Not"` → `"not "`.
String? defaultUnaryOp(String headName) {
  switch (headName) {
    case 'Neg':
      return '-';
    case 'Not':
      return 'not ';
    default:
      return null;
  }
}

/// Translate an IR head name to its surface function name.
///
/// Returns the canonical lowercase MACSYMA / Maple name for built-in
/// functions. Unknown heads are returned as-is.
String defaultFunctionName(String headName) {
  switch (headName) {
    case 'Sin':
      return 'sin';
    case 'Cos':
      return 'cos';
    case 'Tan':
      return 'tan';
    case 'Exp':
      return 'exp';
    case 'Log':
      return 'log';
    case 'Sqrt':
      return 'sqrt';
    case 'Abs':
      return 'abs';
    case 'Asin':
      return 'asin';
    case 'Acos':
      return 'acos';
    case 'Atan':
      return 'atan';
    case 'Sinh':
      return 'sinh';
    case 'Cosh':
      return 'cosh';
    case 'Tanh':
      return 'tanh';
    case 'Asinh':
      return 'asinh';
    case 'Acosh':
      return 'acosh';
    case 'Atanh':
      return 'atanh';
    case 'D':
      return 'diff';
    case 'Integrate':
      return 'integrate';
    case 'Simplify':
      return 'simplify';
    case 'Expand':
      return 'expand';
    case 'Factor':
      return 'factor';
    case 'Subst':
      return 'subst';
    case 'Solve':
      return 'solve';
    case 'Limit':
      return 'limit';
    case 'Taylor':
      return 'taylor';
    case 'Length':
      return 'length';
    case 'First':
      return 'first';
    case 'Rest':
      return 'rest';
    case 'Map':
      return 'map';
    case 'Apply':
      return 'apply';
    default:
      return headName;
  }
}

/// Return the precedence level for [headName].
///
/// Unknown heads are treated as function calls (tightest binding).
int defaultPrecedence(String headName) {
  switch (headName) {
    case 'Or':
      return precOr;
    case 'And':
      return precAnd;
    case 'Not':
      return precNot;
    case 'Equal':
    case 'NotEqual':
    case 'Less':
    case 'Greater':
    case 'LessEqual':
    case 'GreaterEqual':
      return precCmp;
    case 'Add':
    case 'Sub':
      return precAdd;
    case 'Mul':
    case 'Div':
      return precMul;
    case 'Neg':
      return precNeg;
    case 'Pow':
      return precPow;
    default:
      return precCall;
  }
}

/// The minimal contract every dialect must satisfy.
abstract class Dialect {
  /// The dialect's name (`macsyma`, `maple`, …).
  String name();

  /// Format an integer literal.
  String formatInteger(int value);

  /// Format a rational literal.
  String formatRational(int numer, int denom);

  /// Format a float literal.
  String formatFloat(double value);

  /// Format a string literal (with quotes).
  String formatString(String value);

  /// Format a symbol name.
  String formatSymbol(String name);

  /// Infix operator spelling, or null to fall through to
  /// function-call form.
  String? binaryOp(String headName);

  /// Prefix operator spelling, or null to fall through to
  /// function-call form.
  String? unaryOp(String headName);

  /// Surface function name for an IR head.
  String functionName(String headName);

  /// Opening/closing brackets for list literals.
  (String, String) listBrackets();

  /// Opening/closing brackets for function calls.
  (String, String) callBrackets();

  /// Precedence level for parenthesization.
  int precedence(String headName);

  /// Whether the operator groups to the right (`a^(b^c)`).
  bool isRightAssociative(String headName);

  /// Optionally rewrite the node before the walker dispatches
  /// (surface sugar). Returns null to leave the node alone.
  IRNode? trySugar(IRApply node);
}
