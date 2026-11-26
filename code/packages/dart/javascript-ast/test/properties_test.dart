/// Property tests for `coding_adventures_javascript_ast`: JSON
/// round-trips over generated trees, `==`/`eqIgnoringCv`
/// agreement, and the untraced-omits-cv invariant — fixed seeds.
library;

import 'dart:convert';

import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<Expression> genExpr(int depth) {
  final atoms = [
    Gen.constant<Expression>(const Identifier(name: 'x')),
    Gen.constant<Expression>(const NumericLiteral(value: 3, raw: '3')),
    Gen.constant<Expression>(const StringLiteral(value: 's', raw: '"s"')),
    Gen.constant<Expression>(const BooleanLiteral(value: true)),
    Gen.constant<Expression>(const NullLiteral()),
  ];
  if (depth <= 0) return Gen.oneOf(atoms);
  final sub = genExpr(depth - 1);
  return Gen.oneOf([
    ...atoms,
    Gen.tuple2(sub, sub).map((t) => BinaryExpression(
        operator: BinaryOperator.add, left: t.$1, right: t.$2)),
    Gen.tuple2(sub, sub)
        .map((t) => CallExpression(callee: t.$1, arguments: [t.$2])),
    sub.map((e) => ArrayExpression(elements: [e, null])),
    Gen.tuple2(sub, sub).map((t) =>
        ConditionalExpression(test: t.$1, consequent: t.$2, alternate: t.$1)),
  ]);
}

Gen<Statement> genStmt(int depth) {
  final expr = genExpr(depth);
  if (depth <= 0) {
    return expr.map((e) =>
        Statement.expressionStatement(ExpressionStatement(expression: e)));
  }
  final sub = genStmt(depth - 1);
  return Gen.oneOf([
    expr.map((e) =>
        Statement.expressionStatement(ExpressionStatement(expression: e))),
    sub.map((s) => Statement.blockStatement(BlockStatement(body: [s]))),
    Gen.tuple2(expr, sub).map((t) =>
        Statement.ifStatement(IfStatement(test: t.$1, consequent: t.$2))),
    Gen.tuple2(expr, sub).map((t) =>
        Statement.whileStatement(WhileStatement(test: t.$1, body: t.$2))),
    expr.map((e) => Statement.returnStatement(ReturnStatement(argument: e))),
  ]);
}

Gen<Program> genProgram() => Gen.list(0, 3, genStmt(2)).map((items) => Program(
    version: EsVersion.es2025,
    sourceType: SourceType.script,
    body: [for (final s in items) StatementItem(s)]));

bool jsonHasCv(Object? json) {
  if (json is Map) {
    if (json.containsKey('cv')) return true;
    return json.values.any(jsonHasCv);
  }
  if (json is List) return json.any(jsonHasCv);
  return false;
}

void main() {
  group('properties', () {
    test('trees round-trip through json', () {
      check(
        'roundtrip',
        checkProperty<Program>(
          BigInt.from(9201),
          PbtOptions(numTests: 300, seed: BigInt.from(9201)),
          (rng) => genProgram().sample(rng),
          (input) => Program.fromJsonString(input.toJsonString()) == input,
        ),
      );
    });

    test('equality implies cv-ignoring equality', () {
      check(
        'eq-implies-eqIgnoringCv',
        checkProperty<(Program, Program)>(
          BigInt.from(9202),
          PbtOptions(numTests: 300, seed: BigInt.from(9202)),
          (rng) => (genProgram().sample(rng), genProgram().sample(rng)),
          (input) {
            if (input.$1 == input.$2) {
              return input.$1.eqIgnoringCv(input.$2);
            }
            return true;
          },
        ),
      );
    });

    test('untraced trees omit cv everywhere', () {
      check(
        'untraced-omits-cv',
        checkProperty<Program>(
          BigInt.from(9203),
          PbtOptions(numTests: 300, seed: BigInt.from(9203)),
          (rng) => genProgram().sample(rng),
          (input) => !jsonHasCv(jsonDecode(input.toJsonString())),
        ),
      );
    });

    test('expression json always carries a type tag', () {
      check(
        'expr-tagged',
        checkProperty<Expression>(
          BigInt.from(9204),
          PbtOptions(numTests: 300, seed: BigInt.from(9204)),
          (rng) => genExpr(3).sample(rng),
          (input) {
            final json =
                jsonDecode(input.toJsonString()) as Map<String, Object?>;
            return json['type'] is String &&
                (json['type'] as String).isNotEmpty;
          },
        ),
      );
    });
  });
}
