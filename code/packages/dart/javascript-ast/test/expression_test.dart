/// Mirror of the reference crate's `expression.rs` test module:
/// every `#[test]` carries the reference's exact test name.
library;

import 'dart:convert';

import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:test/test.dart';

Expression roundtrip(Expression e) =>
    Expression.fromJsonString(e.toJsonString());

String typeTag(Expression e) =>
    (jsonDecode(e.toJsonString()) as Map<String, Object?>)['type'] as String;

Expression lit(double n) => NumericLiteral(
    cv: null,
    value: n,
    // Rust `(1.0f64).to_string()` prints "1"; mirror that spelling.
    raw: n == n.truncateToDouble() ? '${n.toInt()}' : '$n');

Expression ident(String name) => Identifier(cv: null, name: name);

void main() {
  test('identifier_roundtrips_traced_and_untraced', () {
    const traced = Identifier(cv: 'id.1', name: 'x');
    const untraced = Identifier(name: 'x');
    expect(roundtrip(traced), traced);
    expect(roundtrip(untraced), untraced);
    expect(typeTag(traced), 'Identifier');
  });

  test('private_name_key_roundtrips_and_stays_private', () {
    // A `PrivateName` key round-trips as a `PrivateName` — NOT as an
    // `Identifier`. This is the whole point of the `private_name`
    // serde key.
    const key = PrivateNameKey(PrivateName(name: 'x'));
    final json = jsonEncode(key.toJson());
    expect(json, contains('private_name'));
    final back = PropertyKey.fromJson(jsonDecode(json));
    expect(back, key);
    expect(back, isA<PrivateNameKey>());
  });

  test('private_name_traced_and_identifier_key_unaffected', () {
    const traced = PrivateNameKey(PrivateName(cv: 'pk.1', name: 'm'));
    final j = jsonEncode(traced.toJson());
    expect(PropertyKey.fromJson(jsonDecode(j)), traced);

    const ident = IdentifierKey(Identifier(name: 'x'));
    final ji = jsonEncode(ident.toJson());
    final back = PropertyKey.fromJson(jsonDecode(ji));
    expect(back, isA<IdentifierKey>());
  });

  test('numeric_literal_roundtrips', () {
    const n = NumericLiteral(cv: 'n.1', value: 42, raw: '42');
    expect(roundtrip(n), n);
    expect(typeTag(n), 'NumericLiteral');
  });

  test('numeric_literal_untraced_omits_cv_in_json', () {
    const n = NumericLiteral(value: 1.5, raw: '1.5');
    final json = n.toJsonString();
    expect(json.contains('"cv"'), isFalse);
    expect(roundtrip(n), n);
  });

  test('string_literal_roundtrips', () {
    const s = StringLiteral(cv: 's.1', value: 'hello', raw: '"hello"');
    expect(roundtrip(s), s);
    expect(typeTag(s), 'StringLiteral');
  });

  test('boolean_literal_roundtrips', () {
    const b = BooleanLiteral(cv: 'b.1', value: true);
    expect(roundtrip(b), b);
    expect(typeTag(b), 'BooleanLiteral');
  });

  test('null_literal_roundtrips', () {
    const n = NullLiteral(cv: 'null.1');
    expect(roundtrip(n), n);
    expect(typeTag(n), 'NullLiteral');
  });

  test('undefined_literal_roundtrips_traced', () {
    const u = UndefinedLiteral(cv: 'u.1');
    expect(roundtrip(u), u);
    expect(typeTag(u), 'UndefinedLiteral');
  });

  test('undefined_literal_untraced_omits_cv', () {
    const u = UndefinedLiteral();
    final json = u.toJsonString();
    expect(json.contains('"cv"'), isFalse);
    expect(roundtrip(u), u);
  });

  test('this_expression_roundtrips_traced', () {
    const t = ThisExpression(cv: 'this.1');
    expect(roundtrip(t), t);
    expect(typeTag(t), 'ThisExpression');
  });

  test('this_expression_untraced_omits_cv', () {
    const t = ThisExpression();
    final json = t.toJsonString();
    expect(json.contains('"cv"'), isFalse);
    expect(roundtrip(t), t);
  });

  test('super_roundtrips_traced', () {
    const s = Super(cv: 'super.1');
    expect(roundtrip(s), s);
    expect(typeTag(s), 'Super');
  });

  test('super_untraced_omits_cv', () {
    const s = Super();
    final json = s.toJsonString();
    expect(json.contains('"cv"'), isFalse);
    expect(roundtrip(s), s);
  });

  test('new_target_roundtrips_traced', () {
    const n = NewTarget(cv: 'newTarget.1');
    expect(roundtrip(n), n);
    expect(typeTag(n), 'NewTarget');
  });

  test('new_target_untraced_omits_cv', () {
    const n = NewTarget();
    final json = n.toJsonString();
    expect(json.contains('"cv"'), isFalse);
    expect(roundtrip(n), n);
  });

  test('import_meta_roundtrips_traced', () {
    const n = ImportMeta(cv: 'importMeta.1');
    expect(roundtrip(n), n);
    expect(typeTag(n), 'ImportMeta');
  });

  test('import_meta_untraced_omits_cv', () {
    const n = ImportMeta();
    final json = n.toJsonString();
    expect(json.contains('"cv"'), isFalse);
    expect(roundtrip(n), n);
  });

  test('import_expression_roundtrips_traced', () {
    // import("m") — a dynamic import with a string-literal specifier.
    const n = ImportExpression(
      cv: 'importExpr.1',
      source: StringLiteral(value: 'm', raw: '"m"'),
    );
    expect(roundtrip(n), n);
    expect(typeTag(n), 'ImportExpression');
  });

  test('import_expression_untraced_omits_cv', () {
    const n = ImportExpression(source: Identifier(name: 'spec'));
    final json = n.toJsonString();
    // The node's own `cv` is omitted; the `source` operand is still
    // present.
    expect(json.startsWith('{"type":"ImportExpression","source"'), isTrue);
    expect(roundtrip(n), n);
  });

  test('bigint_literal_decimal_roundtrips', () {
    // 123n — decimal-source bigint.
    const b = BigIntLiteral(cv: 'bi.1', value: '123', raw: '123n');
    expect(roundtrip(b), b);
    expect(typeTag(b), 'BigIntLiteral');
  });

  test('bigint_literal_hex_preserves_raw', () {
    // 0x1fn → value "31", raw "0x1fn".
    const b = BigIntLiteral(value: '31', raw: '0x1fn');
    final json = b.toJsonString();
    expect(json.contains('"cv"'), isFalse);
    expect(json.contains('"value":"31"'), isTrue);
    expect(json.contains('"raw":"0x1fn"'), isTrue);
    expect(roundtrip(b), b);
  });

  test('binary_expression_with_plus_serializes_operator', () {
    final e = BinaryExpression(
      cv: 'e.1',
      operator: BinaryOperator.add,
      left: lit(1),
      right: lit(2),
    );
    final json = e.toJsonString();
    expect(json.contains('"operator":"+"'), isTrue);
    expect(roundtrip(e), e);
    expect(typeTag(e), 'BinaryExpression');
  });

  test('every_binary_operator_round_trips', () {
    for (final entry in [
      (BinaryOperator.eq, '=='),
      (BinaryOperator.notEq, '!='),
      (BinaryOperator.strictEq, '==='),
      (BinaryOperator.strictNotEq, '!=='),
      (BinaryOperator.lt, '<'),
      (BinaryOperator.ltEq, '<='),
      (BinaryOperator.gt, '>'),
      (BinaryOperator.gtEq, '>='),
      (BinaryOperator.leftShift, '<<'),
      (BinaryOperator.rightShift, '>>'),
      (BinaryOperator.unsignedRightShift, '>>>'),
      (BinaryOperator.add, '+'),
      (BinaryOperator.sub, '-'),
      (BinaryOperator.mul, '*'),
      (BinaryOperator.div, '/'),
      (BinaryOperator.mod, '%'),
      (BinaryOperator.exp, '**'),
      (BinaryOperator.bitOr, '|'),
      (BinaryOperator.bitXor, '^'),
      (BinaryOperator.bitAnd, '&'),
      (BinaryOperator.inOp, 'in'),
      (BinaryOperator.instanceOf, 'instanceof'),
    ]) {
      final json = jsonEncode(entry.$1.wire);
      expect(json, '"${entry.$2}"');
      expect(BinaryOperator.fromWire(entry.$2), entry.$1);
    }
  });

  test('logical_expression_distinct_from_binary', () {
    // `a && b` is LogicalExpression, not BinaryExpression.
    final e = LogicalExpression(
      operator: LogicalOperator.and,
      left: ident('a'),
      right: ident('b'),
    );
    expect(typeTag(e), 'LogicalExpression');
    final json = e.toJsonString();
    expect(json.contains('"operator":"&&"'), isTrue);
    expect(roundtrip(e), e);
  });

  test('every_logical_operator_round_trips', () {
    for (final entry in [
      (LogicalOperator.and, '&&'),
      (LogicalOperator.or, '||'),
      (LogicalOperator.nullishCoalescing, '??'),
    ]) {
      final json = jsonEncode(entry.$1.wire);
      expect(json, '"${entry.$2}"');
      expect(LogicalOperator.fromWire(entry.$2), entry.$1);
    }
  });

  test('unary_expression_prefix_true', () {
    final e = UnaryExpression(
      operator: UnaryOperator.not,
      prefix: true,
      argument: ident('x'),
    );
    final json = e.toJsonString();
    expect(json.contains('"prefix":true'), isTrue);
    expect(json.contains('"operator":"!"'), isTrue);
    expect(roundtrip(e), e);
  });

  test('every_unary_operator_round_trips', () {
    for (final entry in [
      (UnaryOperator.negate, '-'),
      (UnaryOperator.plus, '+'),
      (UnaryOperator.not, '!'),
      (UnaryOperator.bitNot, '~'),
      (UnaryOperator.typeOf, 'typeof'),
      (UnaryOperator.voidOp, 'void'),
      (UnaryOperator.deleteOp, 'delete'),
    ]) {
      final json = jsonEncode(entry.$1.wire);
      expect(json, '"${entry.$2}"');
      expect(UnaryOperator.fromWire(entry.$2), entry.$1);
    }
  });

  test('assignment_expression_roundtrips', () {
    final e = AssignmentExpression(
      cv: 'ae.1',
      operator: AssignmentOperator.eq,
      left: const IdentifierTarget(Identifier(name: 'x')),
      right: lit(42),
    );
    final json = e.toJsonString();
    expect(json.contains('"operator":"="'), isTrue);
    expect(roundtrip(e), e);
    expect(typeTag(e), 'AssignmentExpression');
  });

  test('assignment_to_member_target', () {
    // `obj.prop = value`.
    final e = AssignmentExpression(
      operator: AssignmentOperator.addEq,
      left: MemberTarget(MemberExpression(
        object: ident('obj'),
        property: ident('prop'),
        computed: false,
      )),
      right: lit(1),
    );
    final json = e.toJsonString();
    expect(json.contains('"operator":"+="'), isTrue);
    expect(roundtrip(e), e);
  });

  test('conditional_expression_roundtrips', () {
    final e = ConditionalExpression(
      cv: 'c.1',
      test: const BooleanLiteral(value: true),
      consequent: lit(1),
      alternate: lit(2),
    );
    expect(roundtrip(e), e);
    expect(typeTag(e), 'ConditionalExpression');
  });

  test('call_expression_roundtrips', () {
    final e = CallExpression(
      cv: 'call.1',
      callee: ident('f'),
      arguments: [lit(1), lit(2)],
    );
    expect(roundtrip(e), e);
    expect(typeTag(e), 'CallExpression');
  });

  test('member_expression_dot_vs_bracket', () {
    // `obj.foo` — computed = false.
    final dot = MemberExpression(
      object: ident('obj'),
      property: ident('foo'),
      computed: false,
    );
    // `obj[0]` — computed = true with a NumericLiteral property so
    // the difference is structurally observable.
    final bracket = MemberExpression(
      object: ident('obj'),
      property: lit(0),
      computed: true,
    );
    expect(dot == bracket, isFalse);
    expect(roundtrip(dot), dot);
    expect(roundtrip(bracket), bracket);
    expect(typeTag(dot), 'MemberExpression');
  });

  test('array_expression_preserves_elisions', () {
    // `[1, , 3]` — middle element is a hole.
    final e = ArrayExpression(elements: [lit(1), null, lit(3)]);
    expect(roundtrip(e), e);
    expect(typeTag(e), 'ArrayExpression');
  });

  test('object_expression_with_property', () {
    // `{ foo: 1 }`.
    final e = ObjectExpression(properties: [
      PropertyMember(Property(
        kind: PropertyKind.init,
        key: const IdentifierKey(Identifier(name: 'foo')),
        value: lit(1),
        computed: false,
        shorthand: false,
        method: false,
      ))
    ]);
    expect(roundtrip(e), e);
    expect(typeTag(e), 'ObjectExpression');
  });

  test('object_member_spread_round_trips', () {
    // `{...o}` — an `ObjectMember::Spread` survives under the
    // untagged representation.
    final e = ObjectExpression(
        properties: [SpreadMember(SpreadElement(argument: ident('o')))]);
    expect(roundtrip(e), e);
  });

  test('property_kind_serializes_lowercase', () {
    // ESTree uses lowercase "init" / "get" / "set".
    for (final entry in [
      (PropertyKind.init, 'init'),
      (PropertyKind.get, 'get'),
      (PropertyKind.set, 'set'),
    ]) {
      final json = jsonEncode(entry.$1.wire);
      expect(json, '"${entry.$2}"');
    }
  });

  test('function_expression_named_roundtrips_and_tags', () {
    final e = _namedFnExpr();
    expect(roundtrip(e), e);
    expect(typeTag(e), 'FunctionExpression');
  });

  test('function_expression_anonymous_roundtrips', () {
    final e = _anonFnExpr();
    expect(roundtrip(e), e);
    expect(typeTag(e), 'FunctionExpression');
  });

  test('function_expression_anonymous_omits_id_in_json', () {
    // `id: None` must NOT appear in the wire format.
    final json = _anonFnExpr().toJsonString();
    expect(json.contains('"id"'), isFalse);
  });

  test('function_expression_async_key_renames', () {
    // The `isAsync` field serializes as JSON `"async"`.
    final anon = _anonFnExpr() as FunctionExpression;
    final e = FunctionExpression(
        body: anon.body, generator: anon.generator, isAsync: true);
    final json = e.toJsonString();
    expect(json.contains('"async":true'), isTrue);
    expect(json.contains('isAsync'), isFalse);
    expect(roundtrip(e), e);
  });

  test('arrow_concise_body_roundtrips_and_tags', () {
    final e = _conciseArrow();
    expect(roundtrip(e), e);
    expect(typeTag(e), 'ArrowFunctionExpression');
  });

  test('arrow_block_body_roundtrips_and_tags', () {
    final e = _blockArrow();
    expect(roundtrip(e), e);
    expect(typeTag(e), 'ArrowFunctionExpression');
  });

  test('arrow_body_variants_are_distinguished_on_the_wire', () {
    // The untagged ArrowBody must round-trip WITHOUT collapsing the
    // concise/block distinction.
    final concise = _conciseArrow();
    final block = _blockArrow();
    expect(concise == block, isFalse);
    expect(roundtrip(concise), concise);
    expect(roundtrip(block), block);
  });

  test('arrow_async_key_renames', () {
    final arrow = _conciseArrow() as ArrowFunctionExpression;
    final e = ArrowFunctionExpression(
        params: arrow.params, body: arrow.body, isAsync: true);
    final json = e.toJsonString();
    expect(json.contains('"async":true'), isTrue);
    expect(json.contains('isAsync'), isFalse);
    expect(roundtrip(e), e);
  });

  test('template_no_substitution_roundtrips_and_tags', () {
    final e = _noSubTemplate();
    expect(roundtrip(e), e);
    expect(typeTag(e), 'TemplateLiteral');
  });

  test('template_with_substitution_roundtrips', () {
    final e = _oneSubTemplate();
    expect(roundtrip(e), e);
    expect(typeTag(e), 'TemplateLiteral');
  });

  test('template_invariant_quasis_is_one_more_than_expressions', () {
    for (final tmpl in [_noSubTemplate(), _oneSubTemplate()]) {
      final t = tmpl as TemplateLiteral;
      expect(t.quasis.length, t.expressions.length + 1);
      expect(t.quasis.last.tail, isTrue);
    }
  });

  test('template_element_omits_none_cooked_in_json', () {
    final e = TemplateLiteral(
        quasis: [const TemplateElement(raw: r'\unicode', tail: true)]);
    final json = e.toJsonString();
    expect(json.contains('"cooked"'), isFalse);
    expect(roundtrip(e), e);
  });

  test('class_field_with_initializer_roundtrips', () {
    // `class { x = 1 }`.
    final e = _classWith([
      FieldMember(PropertyDefinition(
        key: _identKey('x'),
        value: lit(1),
        computed: false,
        isStatic: false,
      ))
    ]);
    expect(roundtrip(e), e);
  });

  test('class_field_bare_omits_value_in_json', () {
    // `class { y }` — bare field omits `value`.
    final e = _classWith([
      FieldMember(PropertyDefinition(
        key: _identKey('y'),
        computed: false,
        isStatic: false,
      ))
    ]);
    final json = e.toJsonString();
    expect(json.contains('"value"'), isFalse);
    expect(roundtrip(e), e);
  });

  test('class_field_static_serializes_static_camel', () {
    // `class { static z = 2 }` — `isStatic` serializes as `static`.
    final e = _classWith([
      FieldMember(PropertyDefinition(
        key: _identKey('z'),
        value: lit(2),
        computed: false,
        isStatic: true,
      ))
    ]);
    final json = e.toJsonString();
    expect(json.contains('"static":true'), isTrue);
    expect(json.contains('is_static'), isFalse);
    expect(roundtrip(e), e);
  });

  test('class_field_computed_key_roundtrips', () {
    // `class { [a+b] = v }` — computed key round-trips.
    final e = _classWith([
      FieldMember(PropertyDefinition(
        key: ExpressionKey(BinaryExpression(
          operator: BinaryOperator.add,
          left: ident('a'),
          right: ident('b'),
        )),
        value: ident('v'),
        computed: true,
        isStatic: false,
      ))
    ]);
    expect(roundtrip(e), e);
  });

  test('class_static_block_empty_roundtrips', () {
    // `class { static {} }`.
    final e = _classWith([const StaticBlockMember(BlockStatement())]);
    expect(roundtrip(e), e);
  });

  test('class_static_block_with_statement_roundtrips', () {
    final e = _classWith([
      StaticBlockMember(BlockStatement(
          body: [Statement.returnStatement(const ReturnStatement())]))
    ]);
    expect(roundtrip(e), e);
  });

  test('class_static_block_interleaved_with_field_roundtrips', () {
    // `class { x = 1; static {} }`.
    final e = _classWith([
      FieldMember(PropertyDefinition(
        key: _identKey('x'),
        value: lit(1),
        computed: false,
        isStatic: false,
      )),
      const StaticBlockMember(BlockStatement()),
    ]);
    expect(roundtrip(e), e);
  });
}

/// `function f(x) { return x; }` used in value position.
Expression _namedFnExpr() => FunctionExpression(
      cv: 'fe.1',
      id: const Identifier(name: 'f'),
      params: [const IdentifierParam(Identifier(name: 'x'))],
      body: BlockStatement(body: [
        Statement.returnStatement(ReturnStatement(argument: ident('x')))
      ]),
      generator: false,
      isAsync: false,
    );

/// Anonymous `function () {}`.
Expression _anonFnExpr() => const FunctionExpression(
      body: BlockStatement(),
      generator: false,
      isAsync: false,
    );

/// `x => x` — one param, concise body.
Expression _conciseArrow() => ArrowFunctionExpression(
      cv: 'ar.1',
      params: [const IdentifierParam(Identifier(name: 'x'))],
      body: ConciseBody(ident('x')),
      isAsync: false,
    );

/// `() => { return x; }` — zero params, block body.
Expression _blockArrow() => ArrowFunctionExpression(
      body: BlockBody(BlockStatement(body: [
        Statement.returnStatement(ReturnStatement(argument: ident('x')))
      ])),
      isAsync: false,
    );

TemplateElement _quasi(String raw, bool tail) =>
    TemplateElement(raw: raw, cooked: raw, tail: tail);

/// `` `abc` `` — no substitutions.
Expression _noSubTemplate() => TemplateLiteral(
      cv: 'tl.1',
      quasis: [_quasi('abc', true)],
    );

/// `` `a${x}b` `` — one substitution.
Expression _oneSubTemplate() => TemplateLiteral(
      quasis: [_quasi('a', false), _quasi('b', true)],
      expressions: [ident('x')],
    );

/// Build a `class { <members> }` expression.
Expression _classWith(List<ClassMember> members) =>
    ClassExpression(body: members);

PropertyKey _identKey(String name) => IdentifierKey(Identifier(name: name));
