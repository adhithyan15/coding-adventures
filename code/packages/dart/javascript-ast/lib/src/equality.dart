/// Structural AST equality without provenance identity: the
/// shared comparison helpers behind every node's `eqIgnoringCv`.
///
/// CVs identify histories, not JavaScript behavior. These compare
/// only structure/representation: same-length lists element-wise,
/// present/absent options, bit-exact doubles (NaN unequal to itself,
/// +0 unequal to -0). The explicit per-node call sites force new AST
/// shapes to update the contract instead of silently ignoring fields.
library;

import 'expression.dart';

/// Element-wise [Expression] list equality ignoring CVs.
bool eqExpressionList(List<Expression> a, List<Expression> b) =>
    eqList(a, b, (x, y) => x.eqIgnoringCv(y));

/// Optional-[Expression] equality ignoring CVs.
bool eqOptExpression(Expression? a, Expression? b) =>
    eqOpt(a, b, (x, y) => x.eqIgnoringCv(y));

/// Same-length element-wise equality with an explicit comparator.
bool eqList<T>(List<T> a, List<T> b, bool Function(T, T) eq) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (!eq(a[i], b[i])) return false;
  }
  return true;
}

/// Present/absent equality with an explicit comparator for the
/// present-present case.
bool eqOpt<T>(T? a, T? b, bool Function(T, T) eq) {
  if (a == null || b == null) return a == null && b == null;
  return eq(a, b);
}
