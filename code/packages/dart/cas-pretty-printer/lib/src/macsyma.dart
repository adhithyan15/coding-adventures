/// MACSYMA / Maxima dialect.
///
/// Surface syntax conventions:
///
/// - Function calls use parentheses: `sin(x)`, `f(x, y)`.
/// - Lists use square brackets: `[1, 2, 3]`.
/// - Power is `^` (MACSYMA also accepts `**` on input; output uses `^`).
/// - Equality is `=`; not-equal is `#`.
/// - Function names are lowercase, with MACSYMA-specific aliases where the
///   canonical spelling differs: `sin`, `diff`, `ratsimp`, `realpart`, etc.
library;

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';

import 'dialect.dart';

/// MACSYMA/Maxima dialect.
///
/// Use `MacsymaDialect()` when passing to [pretty].
class MacsymaDialect implements Dialect {
  const MacsymaDialect();

  @override
  String name() => 'macsyma';

  // ---- numeric formatting ------------------------------------------------

  @override
  String formatInteger(int value) => value.toString();

  @override
  String formatRational(int numer, int denom) => '$numer/$denom';

  /// Dart's own rendering: it agrees with Rust's `{:?}` on ordinary
  /// values like `3.14` and `2.5`, which is all the reference tests
  /// pin. Known boundary: extreme exponents render in Dart's
  /// spelling (`1e+21`) rather than Rust's (`1e21`).
  @override
  String formatFloat(double value) => '$value';

  @override
  String formatString(String value) => '"$value"';

  @override
  String formatSymbol(String name) => name == 'ImaginaryUnit' ? '%i' : name;

  // ---- operators ---------------------------------------------------------

  @override
  String? binaryOp(String headName) => defaultBinaryOp(headName);

  @override
  String? unaryOp(String headName) => defaultUnaryOp(headName);

  @override
  String functionName(String headName) {
    switch (headName) {
      case 'Select':
        return 'sublist';
      case 'MakeList':
        return 'makelist';
      case 'Inverse':
        return 'invert';
      case 'RatSimplify':
        return 'ratsimp';
      case 'Apart':
        return 'partfrac';
      case 'TrigSimplify':
        return 'trigsimp';
      case 'TrigExpand':
        return 'trigexpand';
      case 'TrigReduce':
        return 'trigreduce';
      case 'Re':
        return 'realpart';
      case 'Im':
        return 'imagpart';
      case 'Arg':
        return 'carg';
      case 'RectForm':
        return 'rectform';
      case 'PolarForm':
        return 'polarform';
      case 'IsPrime':
        return 'primep';
      case 'NextPrime':
        return 'next_prime';
      case 'PrevPrime':
        return 'prev_prime';
      case 'FactorInteger':
        return 'ifactor';
      case 'Divisors':
        return 'divisors';
      case 'Totient':
        return 'totient';
      case 'MoebiusMu':
        return 'moebius';
      case 'JacobiSymbol':
        return 'jacobi';
      case 'ChineseRemainder':
        return 'chinese';
      case 'IntegerLength':
        return 'numdigits';
      default:
        return defaultFunctionName(headName);
    }
  }

  // ---- containers --------------------------------------------------------

  @override
  (String, String) listBrackets() => ('[', ']');

  @override
  (String, String) callBrackets() => ('(', ')');

  // ---- precedence --------------------------------------------------------

  @override
  int precedence(String headName) => defaultPrecedence(headName);

  @override
  bool isRightAssociative(String headName) =>
      // Only `^` is right-associative: `a^b^c` = `a^(b^c)`.
      headName == 'Pow';

  // ---- sugar -------------------------------------------------------------

  @override
  IRNode? trySugar(IRApply node) => macsymaSugar(node);
}

/// Apply MACSYMA surface-sugar rules to [node].
///
/// Called by [MacsymaDialect] and the other dialects that share the
/// same arithmetic surface syntax.
IRNode? macsymaSugar(IRApply node) {
  final head = node.head;
  if (head is! SymbolNode) {
    return null;
  }
  final headName = head.name;

  // Rule 1: Mul(-1, x) → Neg(x)
  //         Mul(-1, x, y, …) → Mul(Neg(x), y, …)
  //
  // This turns `Mul(-1, x)` into `-x` and keeps longer products as
  // `-x*y*...` instead of wrapping the whole product.
  if (headName == 'Mul' && node.args.length >= 2) {
    final first = node.args[0];
    if (first is IntegerNode && first.value == -1) {
      final rest = node.args.sublist(1);
      if (rest.length == 1) {
        return apply(sym('Neg'), rest);
      }
      return apply(sym('Mul'), [
        apply(sym('Neg'), [rest.first]),
        ...rest.sublist(1),
      ]);
    }
  }

  // Rule 2: Add(a, Neg(b)) → Sub(a, b)  [2-arg case only]
  //         Add(a, Mul(b, Neg(c))) → Sub(a, Mul(b, c))
  //         Add(-n, y) → Sub(y, n)
  //
  // Peek one sugar level into the second argument so a negated product
  // becomes a clean subtraction, matching the Python reference behavior.
  if (headName == 'Add' && node.args.length == 2) {
    final a = node.args[0];
    final b = node.args[1];

    IRNode? sugaredB;
    if (b is ApplyNode) {
      sugaredB = macsymaSugar(b.apply);
    }
    final bEffective = sugaredB ?? b;

    if (bEffective is ApplyNode &&
        bEffective.apply.head is SymbolNode &&
        (bEffective.apply.head as SymbolNode).name == 'Neg' &&
        bEffective.apply.args.length == 1) {
      return apply(sym('Sub'), [a, bEffective.apply.args[0]]);
    }

    if (a is IntegerNode && a.value < 0) {
      return apply(sym('Sub'), [b, intNode(-a.value)]);
    }
  }

  // Rule 3: Mul(a, Inv(b)) → Div(a, b)  [2-arg case only]
  //         Mul(a, Neg(b)) → Neg(Mul(a, b))
  //
  // Same caution as Rule 2: only the simple 2-arg multiplication by an
  // inverse or negated factor is sugar'd.
  if (headName == 'Mul' && node.args.length == 2) {
    final b = node.args[1];
    if (b is ApplyNode &&
        b.apply.head is SymbolNode &&
        b.apply.args.length == 1) {
      final bHead = (b.apply.head as SymbolNode).name;
      if (bHead == 'Inv') {
        return apply(sym('Div'), [node.args[0], b.apply.args[0]]);
      }
      if (bHead == 'Neg') {
        return apply(sym('Neg'), [
          apply(sym('Mul'), [node.args[0], b.apply.args[0]])
        ]);
      }
    }
  }

  return null;
}
