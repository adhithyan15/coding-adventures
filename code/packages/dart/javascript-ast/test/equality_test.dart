/// Mirror of the reference crate's `equality.rs` test module.
library;

import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:test/test.dart';

Expression number(double value, String raw, String cv) =>
    NumericLiteral(cv: cv, value: value, raw: raw);

Expression array(Expression value, String cv) =>
    ArrayExpression(cv: cv, elements: [value]);

void main() {
  test('nested_values_ignore_only_provenance', () {
    final left = array(number(2, '2', 'left-leaf'), 'left-root');
    final right = array(number(2, '2', 'right-leaf'), 'right-root');
    expect(left == right, isFalse,
        reason: 'ordinary equality still includes CVs');
    expect(left.eqIgnoringCv(right), isTrue);
    expect(left.eqIgnoringCv(array(number(3, '3', 'other'), 'other')), isFalse);
    expect(
        left.eqIgnoringCv(array(number(2, '2.0', 'other'), 'other')), isFalse);
    expect(left.eqIgnoringCv(number(2, '2', 'other')), isFalse);
  });

  test('numeric_comparison_preserves_javascript_distinctions', () {
    // Folded zero literals can share the same raw spelling.
    expect(number(-0.0, '0', 'a').eqIgnoringCv(number(0.0, '0', 'b')), isFalse);
    expect(
        array(number(-0.0, '0', 'a'), 'a')
            .eqIgnoringCv(array(number(0.0, '0', 'b'), 'b')),
        isFalse);
    expect(
        number(double.nan, 'NaN', 'a')
            .eqIgnoringCv(number(double.nan, 'NaN', 'b')),
        isFalse);
    expect(
        number(double.infinity, 'Infinity', 'a')
            .eqIgnoringCv(number(double.infinity, 'Infinity', 'b')),
        isTrue);
    expect(
        number(double.infinity, 'Infinity', 'a')
            .eqIgnoringCv(number(double.negativeInfinity, 'Infinity', 'b')),
        isFalse);
  });

  test('composite_flags_and_optional_fields_still_matter', () {
    final left = FunctionExpression(
      cv: 'left',
      params: const [],
      body: const BlockStatement(cv: 'body'),
      generator: false,
      isAsync: false,
    );
    final right = FunctionExpression(
      cv: 'right',
      params: const [],
      body: const BlockStatement(cv: 'other-body'),
      generator: false,
      isAsync: false,
    );
    expect(left.eqIgnoringCv(right), isTrue);
    final rightAsync = FunctionExpression(
      cv: 'right',
      params: const [],
      body: const BlockStatement(cv: 'other-body'),
      generator: false,
      isAsync: true,
    );
    expect(left.eqIgnoringCv(rightAsync), isFalse);
    final leftAsync = FunctionExpression(
      cv: 'left',
      params: const [],
      body: const BlockStatement(cv: 'body'),
      generator: false,
      isAsync: true,
    );
    final rightNamed = FunctionExpression(
      cv: 'right',
      id: const Identifier(name: 'named'),
      params: const [],
      body: const BlockStatement(cv: 'other-body'),
      generator: false,
      isAsync: true,
    );
    expect(leftAsync.eqIgnoringCv(rightNamed), isFalse);
  });
}
