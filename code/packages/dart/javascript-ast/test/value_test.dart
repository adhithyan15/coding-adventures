/// Value semantics for every AST node: `==`, `hashCode`,
/// `toString`, and `eqIgnoringCv` on equal pairs, plus
/// field-difference and wrong-type inequalities.
library;

import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:test/test.dart';

void main() {
  group('expression_values', () {
    test('identifier', () {
      const a = Identifier(name: 'x');
      expect(a, const Identifier(name: 'x'));
      expect(a.hashCode, const Identifier(name: 'x').hashCode);
      expect(a.toString(), contains('Identifier'));
      expect(a == const Identifier(name: 'y'), isFalse);
      expect(a == const NumericLiteral(value: 1, raw: '1'), isFalse);
      expect(a.eqIgnoringCv(const Identifier(cv: 'z', name: 'x')), isTrue);
      expect(a.eqIgnoringCv(const Identifier(name: 'y')), isFalse);
    });

    test('numeric_literal', () {
      const a = NumericLiteral(value: 1.5, raw: '1.5');
      expect(a, const NumericLiteral(value: 1.5, raw: '1.5'));
      expect(a.hashCode, const NumericLiteral(value: 1.5, raw: '1.5').hashCode);
      expect(a.toString(), contains('NumericLiteral'));
      expect(a == const NumericLiteral(value: 2.5, raw: '2.5'), isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(
          a.eqIgnoringCv(const NumericLiteral(cv: 'z', value: 1.5, raw: '1.5')),
          isTrue);
      expect(a.eqIgnoringCv(const NumericLiteral(value: 1.5, raw: '1.50')),
          isFalse);
    });

    test('string_literal', () {
      const a = StringLiteral(value: 's', raw: '"s"');
      expect(a, const StringLiteral(value: 's', raw: '"s"'));
      expect(a.hashCode, const StringLiteral(value: 's', raw: '"s"').hashCode);
      expect(a.toString(), contains('StringLiteral'));
      expect(a == const StringLiteral(value: 't', raw: '"t"'), isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(
          a.eqIgnoringCv(const StringLiteral(cv: 'z', value: 's', raw: '"s"')),
          isTrue);
      expect(
          a.eqIgnoringCv(const StringLiteral(value: 's', raw: "'s'")), isFalse);
    });

    test('regexp_literal', () {
      const a = RegExpLiteral(pattern: 'a+', flags: 'g');
      expect(a, const RegExpLiteral(pattern: 'a+', flags: 'g'));
      expect(
          a.hashCode, const RegExpLiteral(pattern: 'a+', flags: 'g').hashCode);
      expect(a.toString(), contains('RegExpLiteral'));
      expect(a == const RegExpLiteral(pattern: 'b', flags: 'g'), isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(
          a.eqIgnoringCv(
              const RegExpLiteral(cv: 'z', pattern: 'a+', flags: 'g')),
          isTrue);
      expect(a.eqIgnoringCv(const RegExpLiteral(pattern: 'a+', flags: 'i')),
          isFalse);
    });

    test('boolean_literal', () {
      const a = BooleanLiteral(value: true);
      expect(a, const BooleanLiteral(value: true));
      expect(a.hashCode, const BooleanLiteral(value: true).hashCode);
      expect(a.toString(), contains('BooleanLiteral'));
      expect(a == const BooleanLiteral(value: false), isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(
          a.eqIgnoringCv(const BooleanLiteral(cv: 'z', value: true)), isTrue);
      expect(a.eqIgnoringCv(const BooleanLiteral(value: false)), isFalse);
    });

    test('null_literal', () {
      const a = NullLiteral();
      expect(a, const NullLiteral());
      expect(a.hashCode, const NullLiteral().hashCode);
      expect(a.toString(), contains('NullLiteral'));
      expect(a == const NullLiteral(cv: 'z'), isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(a.eqIgnoringCv(const NullLiteral(cv: 'z')), isTrue);
    });

    test('undefined_literal', () {
      const a = UndefinedLiteral();
      expect(a, const UndefinedLiteral());
      expect(a.hashCode, const UndefinedLiteral().hashCode);
      expect(a.toString(), contains('UndefinedLiteral'));
      expect(a == const UndefinedLiteral(cv: 'z'), isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(a.eqIgnoringCv(const UndefinedLiteral(cv: 'z')), isTrue);
    });

    test('bigint_literal', () {
      const a = BigIntLiteral(value: '31', raw: '0x1fn');
      expect(a, const BigIntLiteral(value: '31', raw: '0x1fn'));
      expect(
          a.hashCode, const BigIntLiteral(value: '31', raw: '0x1fn').hashCode);
      expect(a.toString(), contains('BigIntLiteral'));
      expect(a == const BigIntLiteral(value: '32', raw: '32n'), isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(
          a.eqIgnoringCv(
              const BigIntLiteral(cv: 'z', value: '31', raw: '0x1fn')),
          isTrue);
      expect(a.eqIgnoringCv(const BigIntLiteral(value: '31', raw: '31n')),
          isFalse);
    });

    test('binary_expression', () {
      const x = Identifier(name: 'x');
      const one = NumericLiteral(value: 1, raw: '1');
      const a =
          BinaryExpression(operator: BinaryOperator.add, left: x, right: one);
      expect(
          a,
          const BinaryExpression(
              operator: BinaryOperator.add, left: x, right: one));
      expect(
          a.hashCode,
          const BinaryExpression(
                  operator: BinaryOperator.add, left: x, right: one)
              .hashCode);
      expect(a.toString(), contains('BinaryExpression'));
      expect(
          a ==
              const BinaryExpression(
                  operator: BinaryOperator.sub, left: x, right: one),
          isFalse);
      expect(a == x, isFalse);
      expect(
          a.eqIgnoringCv(const BinaryExpression(
              cv: 'z', operator: BinaryOperator.add, left: x, right: one)),
          isTrue);
      expect(
          a.eqIgnoringCv(const BinaryExpression(
              operator: BinaryOperator.add, left: one, right: one)),
          isFalse);
    });

    test('logical_expression', () {
      const x = Identifier(name: 'x');
      const a =
          LogicalExpression(operator: LogicalOperator.and, left: x, right: x);
      expect(
          a,
          const LogicalExpression(
              operator: LogicalOperator.and, left: x, right: x));
      expect(
          a.hashCode,
          const LogicalExpression(
                  operator: LogicalOperator.and, left: x, right: x)
              .hashCode);
      expect(a.toString(), contains('LogicalExpression'));
      expect(
          a ==
              const LogicalExpression(
                  operator: LogicalOperator.or, left: x, right: x),
          isFalse);
      expect(a == x, isFalse);
      expect(
          a.eqIgnoringCv(const LogicalExpression(
              cv: 'z', operator: LogicalOperator.and, left: x, right: x)),
          isTrue);
      expect(
          a.eqIgnoringCv(const LogicalExpression(
              operator: LogicalOperator.and,
              left: x,
              right: Identifier(name: 'y'))),
          isFalse);
    });

    test('unary_expression', () {
      const x = Identifier(name: 'x');
      const a = UnaryExpression(
          operator: UnaryOperator.not, prefix: true, argument: x);
      expect(
          a,
          const UnaryExpression(
              operator: UnaryOperator.not, prefix: true, argument: x));
      expect(
          a.hashCode,
          const UnaryExpression(
                  operator: UnaryOperator.not, prefix: true, argument: x)
              .hashCode);
      expect(a.toString(), contains('UnaryExpression'));
      expect(
          a ==
              const UnaryExpression(
                  operator: UnaryOperator.not, prefix: false, argument: x),
          isFalse);
      expect(a == x, isFalse);
      expect(
          a.eqIgnoringCv(const UnaryExpression(
              cv: 'z', operator: UnaryOperator.not, prefix: true, argument: x)),
          isTrue);
      expect(
          a.eqIgnoringCv(const UnaryExpression(
              operator: UnaryOperator.voidOp, prefix: true, argument: x)),
          isFalse);
    });

    test('update_expression', () {
      const x = Identifier(name: 'x');
      const a = UpdateExpression(
          operator: UpdateOperator.increment, prefix: true, argument: x);
      expect(
          a,
          const UpdateExpression(
              operator: UpdateOperator.increment, prefix: true, argument: x));
      expect(
          a.hashCode,
          const UpdateExpression(
                  operator: UpdateOperator.increment, prefix: true, argument: x)
              .hashCode);
      expect(a.toString(), contains('UpdateExpression'));
      expect(
          a ==
              const UpdateExpression(
                  operator: UpdateOperator.decrement,
                  prefix: true,
                  argument: x),
          isFalse);
      expect(a == x, isFalse);
      expect(
          a.eqIgnoringCv(const UpdateExpression(
              cv: 'z',
              operator: UpdateOperator.increment,
              prefix: true,
              argument: x)),
          isTrue);
      expect(
          a.eqIgnoringCv(const UpdateExpression(
              operator: UpdateOperator.increment, prefix: false, argument: x)),
          isFalse);
    });

    test('assignment_expression', () {
      const a = AssignmentExpression(
        operator: AssignmentOperator.eq,
        left: IdentifierTarget(Identifier(name: 'x')),
        right: NumericLiteral(value: 1, raw: '1'),
      );
      expect(
          a,
          const AssignmentExpression(
            operator: AssignmentOperator.eq,
            left: IdentifierTarget(Identifier(name: 'x')),
            right: NumericLiteral(value: 1, raw: '1'),
          ));
      expect(
          a.hashCode,
          const AssignmentExpression(
            operator: AssignmentOperator.eq,
            left: IdentifierTarget(Identifier(name: 'x')),
            right: NumericLiteral(value: 1, raw: '1'),
          ).hashCode);
      expect(a.toString(), contains('AssignmentExpression'));
      expect(
          a ==
              const AssignmentExpression(
                operator: AssignmentOperator.addEq,
                left: IdentifierTarget(Identifier(name: 'x')),
                right: NumericLiteral(value: 1, raw: '1'),
              ),
          isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(
          a.eqIgnoringCv(const AssignmentExpression(
            cv: 'z',
            operator: AssignmentOperator.eq,
            left: IdentifierTarget(Identifier(name: 'x')),
            right: NumericLiteral(value: 1, raw: '1'),
          )),
          isTrue);
      expect(
          a.eqIgnoringCv(const AssignmentExpression(
            operator: AssignmentOperator.eq,
            left: IdentifierTarget(Identifier(name: 'y')),
            right: NumericLiteral(value: 1, raw: '1'),
          )),
          isFalse);
    });

    test('assignment_targets', () {
      const i = IdentifierTarget(Identifier(name: 'x'));
      expect(i, const IdentifierTarget(Identifier(name: 'x')));
      expect(
          i.hashCode, const IdentifierTarget(Identifier(name: 'x')).hashCode);
      expect(i.toString(), contains('IdentifierTarget'));
      expect(i == const IdentifierTarget(Identifier(name: 'y')), isFalse);
      const m = MemberTarget(MemberExpression(
        object: Identifier(name: 'o'),
        property: Identifier(name: 'p'),
        computed: false,
      ));
      expect(i == m, isFalse);
      expect(
          i.eqIgnoringCv(
              const IdentifierTarget(Identifier(cv: 'z', name: 'x'))),
          isTrue);
      expect(m.eqIgnoringCv(i), isFalse);
      expect(m.hashCode, m.hashCode);
      expect(m.toString(), contains('MemberTarget'));
      expect(
          m,
          MemberTarget(MemberExpression(
            object: const Identifier(name: 'o'),
            property: const Identifier(name: 'p'),
            computed: false,
          )));
    });

    test('conditional_expression', () {
      const t = BooleanLiteral(value: true);
      const one = NumericLiteral(value: 1, raw: '1');
      const two = NumericLiteral(value: 2, raw: '2');
      const a = ConditionalExpression(test: t, consequent: one, alternate: two);
      expect(
          a,
          const ConditionalExpression(
              test: t, consequent: one, alternate: two));
      expect(
          a.hashCode,
          const ConditionalExpression(test: t, consequent: one, alternate: two)
              .hashCode);
      expect(a.toString(), contains('ConditionalExpression'));
      expect(
          a ==
              const ConditionalExpression(
                  test: t, consequent: two, alternate: two),
          isFalse);
      expect(a == t, isFalse);
      expect(
          a.eqIgnoringCv(const ConditionalExpression(
              cv: 'z', test: t, consequent: one, alternate: two)),
          isTrue);
      expect(
          a.eqIgnoringCv(const ConditionalExpression(
              test: t, consequent: one, alternate: one)),
          isFalse);
    });

    test('call_expression', () {
      const f = Identifier(name: 'f');
      const one = NumericLiteral(value: 1, raw: '1');
      const a = CallExpression(callee: f, arguments: [one]);
      expect(a, const CallExpression(callee: f, arguments: [one]));
      expect(a.hashCode,
          const CallExpression(callee: f, arguments: [one]).hashCode);
      expect(a.toString(), contains('CallExpression'));
      expect(a == const CallExpression(callee: f), isFalse);
      expect(a == f, isFalse);
      expect(
          a.eqIgnoringCv(
              const CallExpression(cv: 'z', callee: f, arguments: [one])),
          isTrue);
      expect(a.eqIgnoringCv(const CallExpression(callee: f, arguments: [f])),
          isFalse);
    });

    test('new_expression', () {
      const c = Identifier(name: 'C');
      const a = NewExpression(callee: c);
      expect(a, const NewExpression(callee: c));
      expect(a.hashCode, const NewExpression(callee: c).hashCode);
      expect(a.toString(), contains('NewExpression'));
      expect(
          a ==
              const NewExpression(
                  callee: c, arguments: [NumericLiteral(value: 1, raw: '1')]),
          isFalse);
      expect(a == c, isFalse);
      expect(a.eqIgnoringCv(const NewExpression(cv: 'z', callee: c)), isTrue);
      expect(a.eqIgnoringCv(const NewExpression(callee: Identifier(name: 'D'))),
          isFalse);
    });

    test('sequence_expression', () {
      const one = NumericLiteral(value: 1, raw: '1');
      const two = NumericLiteral(value: 2, raw: '2');
      const a = SequenceExpression(expressions: [one, two]);
      expect(a, const SequenceExpression(expressions: [one, two]));
      expect(a.hashCode,
          const SequenceExpression(expressions: [one, two]).hashCode);
      expect(a.toString(), contains('SequenceExpression'));
      expect(a == const SequenceExpression(expressions: [one]), isFalse);
      expect(a == one, isFalse);
      expect(
          a.eqIgnoringCv(
              const SequenceExpression(cv: 'z', expressions: [one, two])),
          isTrue);
      expect(a.eqIgnoringCv(const SequenceExpression(expressions: [two, one])),
          isFalse);
    });

    test('spread_element', () {
      const x = Identifier(name: 'x');
      const a = SpreadElement(argument: x);
      expect(a, const SpreadElement(argument: x));
      expect(a.hashCode, const SpreadElement(argument: x).hashCode);
      expect(a.toString(), contains('SpreadElement'));
      expect(
          a == const SpreadElement(argument: Identifier(name: 'y')), isFalse);
      expect(a == x, isFalse);
      expect(a.eqIgnoringCv(const SpreadElement(cv: 'z', argument: x)), isTrue);
      expect(
          a.eqIgnoringCv(const SpreadElement(
              argument: NumericLiteral(value: 1, raw: '1'))),
          isFalse);
    });

    test('yield_expression', () {
      const one = NumericLiteral(value: 1, raw: '1');
      const a = YieldExpression(delegate: false, argument: one);
      expect(a, const YieldExpression(delegate: false, argument: one));
      expect(a.hashCode,
          const YieldExpression(delegate: false, argument: one).hashCode);
      expect(a.toString(), contains('YieldExpression'));
      expect(
          a == const YieldExpression(delegate: true, argument: one), isFalse);
      expect(a == one, isFalse);
      expect(
          a.eqIgnoringCv(
              const YieldExpression(cv: 'z', delegate: false, argument: one)),
          isTrue);
      expect(a.eqIgnoringCv(const YieldExpression(delegate: false)), isFalse);
    });

    test('await_expression', () {
      const p = Identifier(name: 'p');
      const a = AwaitExpression(argument: p);
      expect(a, const AwaitExpression(argument: p));
      expect(a.hashCode, const AwaitExpression(argument: p).hashCode);
      expect(a.toString(), contains('AwaitExpression'));
      expect(
          a == const AwaitExpression(argument: Identifier(name: 'q')), isFalse);
      expect(a == p, isFalse);
      expect(
          a.eqIgnoringCv(const AwaitExpression(cv: 'z', argument: p)), isTrue);
      expect(a.eqIgnoringCv(AwaitExpression(argument: one())), isFalse);
    });

    test('import_expression', () {
      const m = StringLiteral(value: 'm', raw: '"m"');
      const a = ImportExpression(source: m);
      expect(a, const ImportExpression(source: m));
      expect(a.hashCode, const ImportExpression(source: m).hashCode);
      expect(a.toString(), contains('ImportExpression'));
      expect(
          a ==
              const ImportExpression(
                  source: StringLiteral(value: 'n', raw: '"n"')),
          isFalse);
      expect(a == m, isFalse);
      expect(
          a.eqIgnoringCv(const ImportExpression(cv: 'z', source: m)), isTrue);
      expect(
          a.eqIgnoringCv(const ImportExpression(source: Identifier(name: 'm'))),
          isFalse);
    });

    test('this_expression', () {
      const a = ThisExpression();
      expect(a, const ThisExpression());
      expect(a.hashCode, const ThisExpression().hashCode);
      expect(a.toString(), contains('ThisExpression'));
      expect(a == const ThisExpression(cv: 'z'), isFalse);
      expect(a == const Super(), isFalse);
      expect(a.eqIgnoringCv(const ThisExpression(cv: 'z')), isTrue);
    });

    test('super', () {
      const a = Super();
      expect(a, const Super());
      expect(a.hashCode, const Super().hashCode);
      expect(a.toString(), contains('Super'));
      expect(a == const Super(cv: 'z'), isFalse);
      expect(a == const ThisExpression(), isFalse);
      expect(a.eqIgnoringCv(const Super(cv: 'z')), isTrue);
    });

    test('new_target', () {
      const a = NewTarget();
      expect(a, const NewTarget());
      expect(a.hashCode, const NewTarget().hashCode);
      expect(a.toString(), contains('NewTarget'));
      expect(a == const NewTarget(cv: 'z'), isFalse);
      expect(a == const Super(), isFalse);
      expect(a.eqIgnoringCv(const NewTarget(cv: 'z')), isTrue);
    });

    test('import_meta', () {
      const a = ImportMeta();
      expect(a, const ImportMeta());
      expect(a.hashCode, const ImportMeta().hashCode);
      expect(a.toString(), contains('ImportMeta'));
      expect(a == const ImportMeta(cv: 'z'), isFalse);
      expect(a == const Super(), isFalse);
      expect(a.eqIgnoringCv(const ImportMeta(cv: 'z')), isTrue);
    });

    test('member_expression', () {
      const o = Identifier(name: 'o');
      const p = Identifier(name: 'p');
      const a = MemberExpression(object: o, property: p, computed: false);
      expect(
          a, const MemberExpression(object: o, property: p, computed: false));
      expect(
          a.hashCode,
          const MemberExpression(object: o, property: p, computed: false)
              .hashCode);
      expect(a.toString(), contains('MemberExpression'));
      expect(
          a == const MemberExpression(object: o, property: p, computed: true),
          isFalse);
      expect(a == o, isFalse);
      expect(
          a.eqIgnoringCv(const MemberExpression(
              cv: 'z', object: o, property: p, computed: false)),
          isTrue);
      expect(
          a.eqIgnoringCv(
              const MemberExpression(object: p, property: p, computed: false)),
          isFalse);
    });

    test('optional_member_expression', () {
      const o = Identifier(name: 'o');
      const p = Identifier(name: 'p');
      const a =
          OptionalMemberExpression(object: o, property: p, computed: true);
      expect(
          a,
          const OptionalMemberExpression(
              object: o, property: p, computed: true));
      expect(
          a.hashCode,
          const OptionalMemberExpression(object: o, property: p, computed: true)
              .hashCode);
      expect(a.toString(), contains('OptionalMemberExpression'));
      expect(
          a ==
              const OptionalMemberExpression(
                  object: o, property: p, computed: false),
          isFalse);
      expect(a == o, isFalse);
      expect(
          a.eqIgnoringCv(const OptionalMemberExpression(
              cv: 'z', object: o, property: p, computed: true)),
          isTrue);
      expect(
          a.eqIgnoringCv(
              MemberExpression(object: o, property: p, computed: true)),
          isFalse);
    });

    test('optional_call_expression', () {
      const f = Identifier(name: 'f');
      const a = OptionalCallExpression(callee: f);
      expect(a, const OptionalCallExpression(callee: f));
      expect(a.hashCode, const OptionalCallExpression(callee: f).hashCode);
      expect(a.toString(), contains('OptionalCallExpression'));
      expect(a == const OptionalCallExpression(callee: f, arguments: [f]),
          isFalse);
      expect(a == f, isFalse);
      expect(a.eqIgnoringCv(const OptionalCallExpression(cv: 'z', callee: f)),
          isTrue);
      expect(
          a.eqIgnoringCv(
              const OptionalCallExpression(callee: Identifier(name: 'g'))),
          isFalse);
    });

    test('chain_expression', () {
      const inner = Identifier(name: 'x');
      const a = ChainExpression(expression: inner);
      expect(a, const ChainExpression(expression: inner));
      expect(a.hashCode, const ChainExpression(expression: inner).hashCode);
      expect(a.toString(), contains('ChainExpression'));
      expect(a == const ChainExpression(expression: Identifier(name: 'y')),
          isFalse);
      expect(a == inner, isFalse);
      expect(a.eqIgnoringCv(const ChainExpression(cv: 'z', expression: inner)),
          isTrue);
      expect(
          a.eqIgnoringCv(const ChainExpression(
              expression: NumericLiteral(value: 1, raw: '1'))),
          isFalse);
    });

    test('array_expression', () {
      const one = NumericLiteral(value: 1, raw: '1');
      const a = ArrayExpression(elements: [one, null]);
      expect(a, const ArrayExpression(elements: [one, null]));
      expect(a.hashCode, const ArrayExpression(elements: [one, null]).hashCode);
      expect(a.toString(), contains('ArrayExpression'));
      expect(a == const ArrayExpression(elements: [one]), isFalse);
      expect(a == one, isFalse);
      expect(
          a.eqIgnoringCv(const ArrayExpression(cv: 'z', elements: [one, null])),
          isTrue);
      expect(a.eqIgnoringCv(const ArrayExpression(elements: [null, one])),
          isFalse);
    });

    test('object_expression', () {
      final prop = PropertyMember(Property(
        kind: PropertyKind.init,
        key: const IdentifierKey(Identifier(name: 'k')),
        value: one(),
        computed: false,
        shorthand: false,
        method: false,
      ));
      final a = ObjectExpression(properties: [prop]);
      expect(
          a,
          ObjectExpression(properties: [
            PropertyMember(Property(
              kind: PropertyKind.init,
              key: const IdentifierKey(Identifier(name: 'k')),
              value: one(),
              computed: false,
              shorthand: false,
              method: false,
            ))
          ]));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ObjectExpression'));
      expect(a == const ObjectExpression(), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(ObjectExpression(cv: 'z', properties: [
            PropertyMember(Property(
              kind: PropertyKind.init,
              key: const IdentifierKey(Identifier(name: 'k')),
              value: one(),
              computed: false,
              shorthand: false,
              method: false,
            ))
          ])),
          isTrue);
      expect(a.eqIgnoringCv(const ObjectExpression()), isFalse);
    });

    test('property_members', () {
      Property prop() => Property(
            kind: PropertyKind.get,
            key: const IdentifierKey(Identifier(name: 'k')),
            value: one(),
            computed: true,
            shorthand: true,
            method: true,
          );
      final a = PropertyMember(prop());
      expect(a, PropertyMember(prop()));
      expect(a.hashCode, PropertyMember(prop()).hashCode);
      expect(a.toString(), contains('PropertyMember'));
      expect(a == SpreadMember(SpreadElement(argument: one())), isFalse);
      expect(
          a.eqIgnoringCv(PropertyMember(Property(
            kind: PropertyKind.init,
            key: const IdentifierKey(Identifier(name: 'k')),
            value: one(),
            computed: false,
            shorthand: false,
            method: false,
          ))),
          isFalse);
      final p = prop();
      expect(p, prop());
      expect(p.hashCode, prop().hashCode);
      expect(p.toString(), contains('Property'));
      expect(
          p.eqIgnoringCv(Property(
            kind: PropertyKind.get,
            key: const IdentifierKey(Identifier(name: 'k')),
            value: one(),
            computed: true,
            shorthand: true,
            method: true,
          )),
          isTrue);
    });

    test('spread_member', () {
      final a = SpreadMember(SpreadElement(argument: one()));
      expect(a, SpreadMember(SpreadElement(argument: one())));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('SpreadMember'));
      expect(a == SpreadMember(SpreadElement(argument: two())), isFalse);
      expect(
          a.eqIgnoringCv(SpreadMember(SpreadElement(argument: one()))), isTrue);
    });

    test('private_name', () {
      const a = PrivateName(name: 'x');
      expect(a, const PrivateName(name: 'x'));
      expect(a.hashCode, const PrivateName(name: 'x').hashCode);
      expect(a.toString(), contains('PrivateName'));
      expect(a == const PrivateName(name: 'y'), isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(a.eqIgnoringCv(const PrivateName(cv: 'z', name: 'x')), isTrue);
      expect(a.eqIgnoringCv(const PrivateName(name: 'y')), isFalse);
    });

    test('property_keys', () {
      const i = IdentifierKey(Identifier(name: 'x'));
      expect(i, const IdentifierKey(Identifier(name: 'x')));
      expect(i.hashCode, const IdentifierKey(Identifier(name: 'x')).hashCode);
      expect(i.toString(), contains('IdentifierKey'));
      expect(i == const IdentifierKey(Identifier(name: 'y')), isFalse);
      expect(
          i.eqIgnoringCv(const IdentifierKey(Identifier(cv: 'z', name: 'x'))),
          isTrue);
      const p = PrivateNameKey(PrivateName(name: 'x'));
      expect(p, const PrivateNameKey(PrivateName(name: 'x')));
      expect(p.hashCode, p.hashCode);
      expect(p.toString(), contains('PrivateNameKey'));
      expect(p == i, isFalse);
      expect(p.eqIgnoringCv(i), isFalse);
      const s = StringLiteralKey(StringLiteral(value: 'v', raw: '"v"'));
      expect(s.toString(), contains('StringLiteralKey'));
      expect(s.hashCode, s.hashCode);
      expect(s == i, isFalse);
      expect(s.eqIgnoringCv(i), isFalse);
      const n = NumericLiteralKey(NumericLiteral(value: 1, raw: '1'));
      expect(n.toString(), contains('NumericLiteralKey'));
      expect(n.hashCode, n.hashCode);
      expect(n == i, isFalse);
      expect(n.eqIgnoringCv(i), isFalse);
      final e = ExpressionKey(one());
      expect(e.toString(), contains('ExpressionKey'));
      expect(e.hashCode, e.hashCode);
      expect(e == i, isFalse);
      expect(e.eqIgnoringCv(i), isFalse);
      expect(e.eqIgnoringCv(ExpressionKey(one())), isTrue);
    });

    test('function_expression', () {
      final a = FunctionExpression(
        id: const Identifier(name: 'f'),
        params: [const IdentifierParam(Identifier(name: 'x'))],
        body: const BlockStatement(),
        generator: true,
        isAsync: true,
      );
      expect(
          a,
          FunctionExpression(
            id: const Identifier(name: 'f'),
            params: [const IdentifierParam(Identifier(name: 'x'))],
            body: const BlockStatement(),
            generator: true,
            isAsync: true,
          ));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('FunctionExpression'));
      expect(
          a ==
              const FunctionExpression(
                body: BlockStatement(),
                generator: false,
                isAsync: false,
              ),
          isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(
          a.eqIgnoringCv(FunctionExpression(
            cv: 'z',
            id: const Identifier(name: 'f'),
            params: [const IdentifierParam(Identifier(name: 'x'))],
            body: const BlockStatement(),
            generator: true,
            isAsync: true,
          )),
          isTrue);
      expect(
          a.eqIgnoringCv(const FunctionExpression(
            body: BlockStatement(),
            generator: false,
            isAsync: false,
          )),
          isFalse);
    });

    test('class_expression', () {
      const a = ClassExpression(
        id: Identifier(name: 'C'),
        superClass: Identifier(name: 'B'),
      );
      expect(
          a,
          const ClassExpression(
            id: Identifier(name: 'C'),
            superClass: Identifier(name: 'B'),
          ));
      expect(
          a.hashCode,
          const ClassExpression(
            id: Identifier(name: 'C'),
            superClass: Identifier(name: 'B'),
          ).hashCode);
      expect(a.toString(), contains('ClassExpression'));
      expect(a == const ClassExpression(), isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(
          a.eqIgnoringCv(const ClassExpression(
            cv: 'z',
            id: Identifier(name: 'C'),
            superClass: Identifier(name: 'B'),
          )),
          isTrue);
      expect(a.eqIgnoringCv(const ClassExpression()), isFalse);
    });

    test('class_members', () {
      final m = MethodMember(MethodDefinition(
        key: const IdentifierKey(Identifier(name: 'm')),
        kind: MethodKind.get,
        value: const FunctionExpression(
          body: BlockStatement(),
          generator: false,
          isAsync: false,
        ),
        computed: true,
        isStatic: true,
      ));
      expect(
          m,
          MethodMember(MethodDefinition(
            key: const IdentifierKey(Identifier(name: 'm')),
            kind: MethodKind.get,
            value: const FunctionExpression(
              body: BlockStatement(),
              generator: false,
              isAsync: false,
            ),
            computed: true,
            isStatic: true,
          )));
      expect(m.hashCode, m.hashCode);
      expect(m.toString(), contains('MethodMember'));
      expect(
          m,
          isNot(FieldMember(PropertyDefinition(
            key: const IdentifierKey(Identifier(name: 'm')),
            computed: false,
            isStatic: false,
          ))));
      expect(
          m.eqIgnoringCv(MethodMember(MethodDefinition(
            cv: 'z',
            key: const IdentifierKey(Identifier(name: 'm')),
            kind: MethodKind.get,
            value: const FunctionExpression(
              body: BlockStatement(),
              generator: false,
              isAsync: false,
            ),
            computed: true,
            isStatic: true,
          ))),
          isTrue);
      expect(
          m.eqIgnoringCv(FieldMember(PropertyDefinition(
            key: const IdentifierKey(Identifier(name: 'm')),
            computed: false,
            isStatic: false,
          ))),
          isFalse);
      const md = MethodDefinition(
        key: IdentifierKey(Identifier(name: 'm')),
        kind: MethodKind.set,
        value: FunctionExpression(
          body: BlockStatement(),
          generator: false,
          isAsync: false,
        ),
        computed: false,
        isStatic: false,
      );
      expect(md.toString(), contains('MethodDefinition'));
      expect(md.hashCode, md.hashCode);
      expect(
          md.eqIgnoringCv(const MethodDefinition(
            key: IdentifierKey(Identifier(name: 'm')),
            kind: MethodKind.method,
            value: FunctionExpression(
              body: BlockStatement(),
              generator: false,
              isAsync: false,
            ),
            computed: false,
            isStatic: false,
          )),
          isFalse);
      const pd = PropertyDefinition(
        key: IdentifierKey(Identifier(name: 'f')),
        computed: false,
        isStatic: false,
      );
      expect(pd.toString(), contains('PropertyDefinition'));
      expect(pd.hashCode, pd.hashCode);
      expect(
          pd.eqIgnoringCv(const PropertyDefinition(
            key: IdentifierKey(Identifier(name: 'f')),
            value: NumericLiteral(value: 1, raw: '1'),
            computed: false,
            isStatic: false,
          )),
          isFalse);
      const sb = StaticBlockMember(BlockStatement());
      expect(sb.toString(), contains('StaticBlockMember'));
      expect(sb.hashCode, sb.hashCode);
      expect(sb.eqIgnoringCv(const StaticBlockMember(BlockStatement(body: []))),
          isTrue);
      expect(
          sb.eqIgnoringCv(FieldMember(PropertyDefinition(
            key: const IdentifierKey(Identifier(name: 'f')),
            computed: false,
            isStatic: false,
          ))),
          isFalse);
    });

    test('arrow_function_expression', () {
      final a = ArrowFunctionExpression(
        params: [const IdentifierParam(Identifier(name: 'x'))],
        body: ConciseBody(one()),
        isAsync: true,
      );
      expect(
          a,
          ArrowFunctionExpression(
            params: [const IdentifierParam(Identifier(name: 'x'))],
            body: ConciseBody(one()),
            isAsync: true,
          ));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ArrowFunctionExpression'));
      expect(
          a ==
              ArrowFunctionExpression(
                body: ConciseBody(one()),
                isAsync: false,
              ),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(ArrowFunctionExpression(
            cv: 'z',
            params: [const IdentifierParam(Identifier(name: 'x'))],
            body: ConciseBody(one()),
            isAsync: true,
          )),
          isTrue);
      expect(
          a.eqIgnoringCv(ArrowFunctionExpression(
            params: [const IdentifierParam(Identifier(name: 'x'))],
            body: const BlockBody(BlockStatement()),
            isAsync: true,
          )),
          isFalse);
    });

    test('arrow_bodies', () {
      final c = ConciseBody(one());
      expect(c, ConciseBody(one()));
      expect(c.hashCode, c.hashCode);
      expect(c.toString(), contains('ConciseBody'));
      const b = BlockBody(BlockStatement());
      expect(b, const BlockBody(BlockStatement()));
      expect(b.hashCode, b.hashCode);
      expect(b.toString(), contains('BlockBody'));
      expect(c == b, isFalse);
      expect(c.eqIgnoringCv(b), isFalse);
      expect(c.eqIgnoringCv(ConciseBody(one())), isTrue);
    });

    test('template_literal', () {
      final a = TemplateLiteral(
        quasis: const [
          TemplateElement(raw: 'a', cooked: 'a', tail: false),
          TemplateElement(raw: 'b', cooked: 'b', tail: true),
        ],
        expressions: [one()],
      );
      expect(
          a,
          TemplateLiteral(
            quasis: const [
              TemplateElement(raw: 'a', cooked: 'a', tail: false),
              TemplateElement(raw: 'b', cooked: 'b', tail: true),
            ],
            expressions: [one()],
          ));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('TemplateLiteral'));
      expect(a == TemplateLiteral(quasis: const [], expressions: const []),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(TemplateLiteral(
            cv: 'z',
            quasis: const [
              TemplateElement(raw: 'a', cooked: 'a', tail: false),
              TemplateElement(raw: 'b', cooked: 'b', tail: true),
            ],
            expressions: [one()],
          )),
          isTrue);
      expect(
          a.eqIgnoringCv(TemplateLiteral(
            quasis: const [
              TemplateElement(raw: 'a', cooked: 'a', tail: false),
              TemplateElement(raw: 'c', cooked: 'c', tail: true),
            ],
            expressions: [one()],
          )),
          isFalse);
    });

    test('template_element', () {
      const a = TemplateElement(raw: 'a', cooked: 'a', tail: false);
      expect(a, const TemplateElement(raw: 'a', cooked: 'a', tail: false));
      expect(a.hashCode,
          const TemplateElement(raw: 'a', cooked: 'a', tail: false).hashCode);
      expect(a.toString(), contains('TemplateElement'));
      expect(a == const TemplateElement(raw: 'a', cooked: 'a', tail: true),
          isFalse);
      expect(a == const Identifier(name: 'x'), isFalse);
      expect(
          a.eqIgnoringCv(const TemplateElement(
              cv: 'z', raw: 'a', cooked: 'a', tail: false)),
          isTrue);
      expect(a.eqIgnoringCv(const TemplateElement(raw: 'a', tail: false)),
          isFalse);
    });

    test('tagged_template_expression', () {
      final quasi = TemplateLiteral(
          quasis: const [TemplateElement(raw: 'x', cooked: 'x', tail: true)]);
      final a = TaggedTemplateExpression(tag: one(), quasi: quasi);
      expect(a, TaggedTemplateExpression(tag: one(), quasi: quasi));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('TaggedTemplateExpression'));
      expect(a == TaggedTemplateExpression(tag: two(), quasi: quasi), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(
              TaggedTemplateExpression(cv: 'z', tag: one(), quasi: quasi)),
          isTrue);
      expect(
          a.eqIgnoringCv(TaggedTemplateExpression(
              tag: one(),
              quasi: TemplateLiteral(quasis: const [
                TemplateElement(raw: 'y', cooked: 'y', tail: true)
              ]))),
          isFalse);
    });

    test('operator_wire_errors', () {
      expect(() => BinaryOperator.fromWire('??'),
          throwsA(isA<AstFormatException>()));
      expect(() => LogicalOperator.fromWire('=='),
          throwsA(isA<AstFormatException>()));
      expect(() => UnaryOperator.fromWire('++'),
          throwsA(isA<AstFormatException>()));
      expect(() => UpdateOperator.fromWire('+'),
          throwsA(isA<AstFormatException>()));
      expect(() => AssignmentOperator.fromWire('+'),
          throwsA(isA<AstFormatException>()));
      expect(() => PropertyKind.fromWire('Init'),
          throwsA(isA<AstFormatException>()));
      expect(() => MethodKind.fromWire('Method'),
          throwsA(isA<AstFormatException>()));
    });
  });

  group('declaration_values', () {
    test('variable_declaration', () {
      final a = VariableDeclaration(
        kind: VarKind.let,
        declarations: [
          VariableDeclarator(
            id: const IdentifierBinding(Identifier(name: 'x')),
            init: one(),
          )
        ],
      );
      expect(
          a,
          VariableDeclaration(
            kind: VarKind.let,
            declarations: [
              VariableDeclarator(
                id: const IdentifierBinding(Identifier(name: 'x')),
                init: one(),
              )
            ],
          ));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('VariableDeclaration'));
      expect(a == VariableDeclaration(kind: VarKind.var_), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(VariableDeclaration(
            cv: 'z',
            kind: VarKind.let,
            declarations: [
              VariableDeclarator(
                id: const IdentifierBinding(Identifier(name: 'x')),
                init: one(),
              )
            ],
          )),
          isTrue);
      expect(
          a.eqIgnoringCv(VariableDeclaration(
            kind: VarKind.const_,
            declarations: [
              VariableDeclarator(
                id: const IdentifierBinding(Identifier(name: 'x')),
                init: one(),
              )
            ],
          )),
          isFalse);
    });

    test('variable_declarator', () {
      const a = VariableDeclarator(
        id: IdentifierBinding(Identifier(name: 'x')),
        init: NumericLiteral(value: 1, raw: '1'),
      );
      expect(
          a,
          const VariableDeclarator(
            id: IdentifierBinding(Identifier(name: 'x')),
            init: NumericLiteral(value: 1, raw: '1'),
          ));
      expect(
          a.hashCode,
          const VariableDeclarator(
            id: IdentifierBinding(Identifier(name: 'x')),
            init: NumericLiteral(value: 1, raw: '1'),
          ).hashCode);
      expect(a.toString(), contains('VariableDeclarator'));
      expect(
          a ==
              const VariableDeclarator(
                  id: IdentifierBinding(Identifier(name: 'x'))),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(const VariableDeclarator(
            cv: 'z',
            id: IdentifierBinding(Identifier(name: 'x')),
            init: NumericLiteral(value: 1, raw: '1'),
          )),
          isTrue);
      expect(
          a.eqIgnoringCv(const VariableDeclarator(
            id: IdentifierBinding(Identifier(name: 'y')),
            init: NumericLiteral(value: 1, raw: '1'),
          )),
          isFalse);
    });

    test('identifier_binding', () {
      const a = IdentifierBinding(Identifier(name: 'x'));
      expect(a, const IdentifierBinding(Identifier(name: 'x')));
      expect(
          a.hashCode, const IdentifierBinding(Identifier(name: 'x')).hashCode);
      expect(a.toString(), contains('IdentifierBinding'));
      expect(a == const IdentifierBinding(Identifier(name: 'y')), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(
              const IdentifierBinding(Identifier(cv: 'z', name: 'x'))),
          isTrue);
    });

    test('function_declaration', () {
      final a = FunctionDeclaration(
        id: const Identifier(name: 'f'),
        params: [const IdentifierParam(Identifier(name: 'x'))],
        body: const BlockStatement(),
        generator: true,
        isAsync: true,
      );
      expect(
          a,
          FunctionDeclaration(
            id: const Identifier(name: 'f'),
            params: [const IdentifierParam(Identifier(name: 'x'))],
            body: const BlockStatement(),
            generator: true,
            isAsync: true,
          ));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('FunctionDeclaration'));
      expect(
          a ==
              FunctionDeclaration(
                id: const Identifier(name: 'g'),
                body: const BlockStatement(),
                generator: false,
                isAsync: false,
              ),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(FunctionDeclaration(
            cv: 'z',
            id: const Identifier(name: 'f'),
            params: [const IdentifierParam(Identifier(name: 'x'))],
            body: const BlockStatement(),
            generator: true,
            isAsync: true,
          )),
          isTrue);
      expect(
          a.eqIgnoringCv(FunctionDeclaration(
            id: const Identifier(name: 'f'),
            body: const BlockStatement(),
            generator: false,
            isAsync: false,
          )),
          isFalse);
    });

    test('function_params', () {
      const i = IdentifierParam(Identifier(name: 'x'));
      expect(i, const IdentifierParam(Identifier(name: 'x')));
      expect(i.hashCode, i.hashCode);
      expect(i.toString(), contains('IdentifierParam'));
      const r = RestParam(RestElement(argument: Identifier(name: 'rest')));
      expect(r.toString(), contains('RestParam'));
      expect(r.hashCode, r.hashCode);
      expect(i == r, isFalse);
      expect(i.eqIgnoringCv(r), isFalse);
      expect(
          i.eqIgnoringCv(const IdentifierParam(Identifier(cv: 'z', name: 'x'))),
          isTrue);
      final ap = AssignmentParam(AssignmentPattern(
        left: const Identifier(name: 'a'),
        right: one(),
      ));
      expect(ap.toString(), contains('AssignmentParam'));
      expect(ap.hashCode, ap.hashCode);
      expect(ap == i, isFalse);
      expect(ap.eqIgnoringCv(i), isFalse);
      expect(
          ap.eqIgnoringCv(AssignmentParam(AssignmentPattern(
            left: const Identifier(name: 'a'),
            right: one(),
          ))),
          isTrue);
      const re = RestElement(argument: Identifier(name: 'r'));
      expect(re.toString(), contains('RestElement'));
      expect(re.hashCode, re.hashCode);
      expect(re, const RestElement(argument: Identifier(name: 'r')));
      expect(
          re.eqIgnoringCv(
              const RestElement(cv: 'z', argument: Identifier(name: 'r'))),
          isTrue);
      expect(
          re.eqIgnoringCv(const RestElement(argument: Identifier(name: 's'))),
          isFalse);
      final pat =
          AssignmentPattern(left: const Identifier(name: 'a'), right: one());
      expect(pat.toString(), contains('AssignmentPattern'));
      expect(pat.hashCode, pat.hashCode);
      expect(pat,
          AssignmentPattern(left: const Identifier(name: 'a'), right: one()));
      expect(
          pat.eqIgnoringCv(AssignmentPattern(
              left: const Identifier(name: 'a'), right: one())),
          isTrue);
    });

    test('class_declaration', () {
      const a = ClassDeclaration(id: Identifier(name: 'C'));
      expect(a, const ClassDeclaration(id: Identifier(name: 'C')));
      expect(a.hashCode,
          const ClassDeclaration(id: Identifier(name: 'C')).hashCode);
      expect(a.toString(), contains('ClassDeclaration'));
      expect(a == const ClassDeclaration(id: Identifier(name: 'D')), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(
              const ClassDeclaration(cv: 'z', id: Identifier(name: 'C'))),
          isTrue);
      expect(
          a.eqIgnoringCv(const ClassDeclaration(
              id: Identifier(name: 'C'), superClass: Identifier(name: 'B'))),
          isFalse);
    });

    test('import_declaration', () {
      final a = ImportDeclaration(
        specifiers: [DefaultImport(const Identifier(name: 'd'))],
        source: const StringLiteral(value: 'y', raw: '"y"'),
      );
      expect(
          a,
          ImportDeclaration(
            specifiers: [DefaultImport(const Identifier(name: 'd'))],
            source: const StringLiteral(value: 'y', raw: '"y"'),
          ));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ImportDeclaration'));
      expect(
          a ==
              ImportDeclaration(
                  source: const StringLiteral(value: 'y', raw: '"y"')),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(ImportDeclaration(
            cv: 'z',
            specifiers: [DefaultImport(const Identifier(name: 'd'))],
            source: const StringLiteral(value: 'y', raw: '"y"'),
          )),
          isTrue);
      expect(
          a.eqIgnoringCv(ImportDeclaration(
            specifiers: [NamespaceImport(const Identifier(name: 'd'))],
            source: const StringLiteral(value: 'y', raw: '"y"'),
          )),
          isFalse);
    });

    test('import_specifiers', () {
      const d = DefaultImport(Identifier(name: 'x'));
      expect(d.toString(), contains('DefaultImport'));
      expect(d.hashCode, d.hashCode);
      expect(d, const DefaultImport(Identifier(name: 'x')));
      expect(
          d.eqIgnoringCv(const DefaultImport(Identifier(cv: 'z', name: 'x'))),
          isTrue);
      const n = NamespaceImport(Identifier(name: 'x'));
      expect(n.toString(), contains('NamespaceImport'));
      expect(n.hashCode, n.hashCode);
      expect(d == n, isFalse);
      expect(d.eqIgnoringCv(n), isFalse);
      const named = NamedImport(
          imported: Identifier(name: 'a'), local: Identifier(name: 'b'));
      expect(named.toString(), contains('NamedImport'));
      expect(named.hashCode, named.hashCode);
      expect(
          named,
          const NamedImport(
              imported: Identifier(name: 'a'), local: Identifier(name: 'b')));
      expect(named == d, isFalse);
      expect(named.eqIgnoringCv(d), isFalse);
      expect(
          named.eqIgnoringCv(const NamedImport(
              imported: Identifier(name: 'a'), local: Identifier(name: 'c'))),
          isFalse);
    });

    test('export_named_declaration', () {
      final a = ExportNamedDeclaration(
        declaration: VariableDeclaration(kind: VarKind.const_),
        specifiers: [
          const ExportSpecifier(
              local: Identifier(name: 'a'), exported: Identifier(name: 'a'))
        ],
        source: const StringLiteral(value: 'y', raw: '"y"'),
      );
      expect(
          a,
          ExportNamedDeclaration(
            declaration: VariableDeclaration(kind: VarKind.const_),
            specifiers: [
              const ExportSpecifier(
                  local: Identifier(name: 'a'), exported: Identifier(name: 'a'))
            ],
            source: const StringLiteral(value: 'y', raw: '"y"'),
          ));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ExportNamedDeclaration'));
      expect(a == const ExportNamedDeclaration(), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(ExportNamedDeclaration(
            cv: 'z',
            declaration: VariableDeclaration(kind: VarKind.const_),
            specifiers: [
              const ExportSpecifier(
                  local: Identifier(name: 'a'), exported: Identifier(name: 'a'))
            ],
            source: const StringLiteral(value: 'y', raw: '"y"'),
          )),
          isTrue);
      expect(a.eqIgnoringCv(const ExportNamedDeclaration()), isFalse);
    });

    test('export_specifier', () {
      const e = ExportSpecifier(
          local: Identifier(name: 'a'), exported: Identifier(name: 'b'));
      expect(
          e,
          const ExportSpecifier(
              local: Identifier(name: 'a'), exported: Identifier(name: 'b')));
      expect(
          e.hashCode,
          const ExportSpecifier(
                  local: Identifier(name: 'a'), exported: Identifier(name: 'b'))
              .hashCode);
      expect(e.toString(), contains('ExportSpecifier'));
      expect(
          e ==
              const ExportSpecifier(
                  local: Identifier(name: 'a'),
                  exported: Identifier(name: 'a')),
          isFalse);
      expect(e == one(), isFalse);
      expect(
          e.eqIgnoringCv(const ExportSpecifier(
              local: Identifier(name: 'a'), exported: Identifier(name: 'b'))),
          isTrue);
    });

    test('export_default_declaration', () {
      final a = ExportDefaultDeclaration(declaration: DefaultExpression(one()));
      expect(
          a, ExportDefaultDeclaration(declaration: DefaultExpression(one())));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ExportDefaultDeclaration'));
      expect(
          a == ExportDefaultDeclaration(declaration: DefaultExpression(two())),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(ExportDefaultDeclaration(
              cv: 'z', declaration: DefaultExpression(one()))),
          isTrue);
      expect(
          a.eqIgnoringCv(
              ExportDefaultDeclaration(declaration: DefaultExpression(two()))),
          isFalse);
    });

    test('export_default_kinds', () {
      final e = DefaultExpression(one());
      expect(e.toString(), contains('DefaultExpression'));
      expect(e.hashCode, e.hashCode);
      expect(e, DefaultExpression(one()));
      expect(e == DefaultExpression(two()), isFalse);
      expect(e.eqIgnoringCv(DefaultExpression(one())), isTrue);
      final f = DefaultFunction(FunctionDeclaration(
        id: const Identifier(name: 'f'),
        body: const BlockStatement(),
        generator: false,
        isAsync: false,
      ));
      expect(f.toString(), contains('DefaultFunction'));
      expect(f.hashCode, f.hashCode);
      expect(e == f, isFalse);
      expect(e.eqIgnoringCv(f), isFalse);
      final c = DefaultClass(const ClassDeclaration(id: Identifier(name: 'C')));
      expect(c.toString(), contains('DefaultClass'));
      expect(c.hashCode, c.hashCode);
      expect(e == c, isFalse);
      expect(e.eqIgnoringCv(c), isFalse);
      expect(f == c, isFalse);
    });

    test('export_all_declaration', () {
      const a = ExportAllDeclaration(
          exported: Identifier(name: 'ns'),
          source: StringLiteral(value: 'y', raw: '"y"'));
      expect(
          a,
          const ExportAllDeclaration(
              exported: Identifier(name: 'ns'),
              source: StringLiteral(value: 'y', raw: '"y"')));
      expect(
          a.hashCode,
          const ExportAllDeclaration(
                  exported: Identifier(name: 'ns'),
                  source: StringLiteral(value: 'y', raw: '"y"'))
              .hashCode);
      expect(a.toString(), contains('ExportAllDeclaration'));
      expect(
          a ==
              const ExportAllDeclaration(
                  source: StringLiteral(value: 'y', raw: '"y"')),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(const ExportAllDeclaration(
              cv: 'z',
              exported: Identifier(name: 'ns'),
              source: StringLiteral(value: 'y', raw: '"y"'))),
          isTrue);
      expect(
          a.eqIgnoringCv(const ExportAllDeclaration(
              exported: Identifier(name: 'm'),
              source: StringLiteral(value: 'y', raw: '"y"'))),
          isFalse);
    });

    test('var_kind_wire_error', () {
      expect(() => VarKind.fromWire('Var'), throwsA(isA<AstFormatException>()));
    });
  });

  group('statement_values', () {
    Statement empty() => Statement.emptyStatement(const EmptyStatement());

    test('tagged_wrappers', () {
      final t = Tagged(TaggedStatementEmpty(const EmptyStatement()));
      expect(t, Tagged(const TaggedStatementEmpty(EmptyStatement())));
      expect(t.hashCode, t.hashCode);
      expect(t.toString(), contains('Tagged'));
      final d = DeclarationStatement(VariableDeclaration(kind: VarKind.let));
      expect(d.toString(), contains('DeclarationStatement'));
      expect(d.hashCode, d.hashCode);
      expect(t == d, isFalse);
      expect(t.eqIgnoringCv(d), isFalse);
      expect(
          t.eqIgnoringCv(
              Tagged(const TaggedStatementEmpty(EmptyStatement(cv: 'z')))),
          isTrue);
      expect(
          d.eqIgnoringCv(DeclarationStatement(
              VariableDeclaration(cv: 'z', kind: VarKind.let))),
          isTrue);
    });

    test('tagged_statement_variants', () {
      // One representative of each arm: toString + hashCode +
      // cross-variant inequality exercise every wrapper.
      final variants = <TaggedStatement>[
        TaggedStatementExpression(ExpressionStatement(expression: one())),
        const TaggedStatementBlock(BlockStatement()),
        TaggedStatementIf(IfStatement(test: one(), consequent: empty())),
        TaggedStatementWhile(WhileStatement(test: one(), body: empty())),
        TaggedStatementDoWhile(DoWhileStatement(body: empty(), test: one())),
        TaggedStatementFor(ForStatement(body: empty())),
        TaggedStatementForIn(ForInStatement(
            left: ForInitExpression(one()), right: one(), body: empty())),
        TaggedStatementForOf(ForOfStatement(
            left: ForInitExpression(one()), right: one(), body: empty())),
        const TaggedStatementReturn(ReturnStatement()),
        const TaggedStatementBreak(BreakStatement()),
        const TaggedStatementContinue(ContinueStatement()),
        TaggedStatementLabeled(LabeledStatement(
            label: const Identifier(name: 'l'), body: empty())),
        TaggedStatementThrow(ThrowStatement(argument: one())),
        TaggedStatementSwitch(SwitchStatement(discriminant: one())),
        TaggedStatementTry(TryStatement(
            block: const BlockStatement(),
            handler: CatchClause(
                param: const Identifier(name: 'e'),
                body: const BlockStatement()))),
        const TaggedStatementEmpty(EmptyStatement()),
        const TaggedStatementDebugger(DebuggerStatement()),
        TaggedStatementWith(WithStatement(object: one(), body: empty())),
      ];
      for (var i = 0; i < variants.length; i++) {
        expect(variants[i].toString(), contains('TaggedStatement'));
        expect(variants[i].hashCode, variants[i].hashCode);
        expect(variants[i].eqIgnoringCv(variants[i]), isTrue);
        for (var j = 0; j < variants.length; j++) {
          if (i == j) continue;
          expect(variants[i] == variants[j], isFalse);
          expect(variants[i].eqIgnoringCv(variants[j]), isFalse);
        }
      }
    });

    test('expression_statement', () {
      final a = ExpressionStatement(expression: one());
      expect(a, ExpressionStatement(expression: one()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ExpressionStatement'));
      expect(a == ExpressionStatement(expression: two()), isFalse);
      expect(a == one(), isFalse);
      expect(a.eqIgnoringCv(ExpressionStatement(cv: 'z', expression: one())),
          isTrue);
      expect(a.eqIgnoringCv(ExpressionStatement(expression: two())), isFalse);
    });

    test('block_statement', () {
      final a = BlockStatement(body: [empty()]);
      expect(a, BlockStatement(body: [empty()]));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('BlockStatement'));
      expect(a == const BlockStatement(), isFalse);
      expect(a == one(), isFalse);
      expect(a.eqIgnoringCv(BlockStatement(cv: 'z', body: [empty()])), isTrue);
      expect(a.eqIgnoringCv(const BlockStatement()), isFalse);
    });

    test('if_statement', () {
      final a =
          IfStatement(test: one(), consequent: empty(), alternate: empty());
      expect(
          a, IfStatement(test: one(), consequent: empty(), alternate: empty()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('IfStatement'));
      expect(a == IfStatement(test: two(), consequent: empty()), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(IfStatement(
              cv: 'z', test: one(), consequent: empty(), alternate: empty())),
          isTrue);
      expect(a.eqIgnoringCv(IfStatement(test: one(), consequent: empty())),
          isFalse);
    });

    test('while_statement', () {
      final a = WhileStatement(test: one(), body: empty());
      expect(a, WhileStatement(test: one(), body: empty()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('WhileStatement'));
      expect(a == WhileStatement(test: two(), body: empty()), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(WhileStatement(cv: 'z', test: one(), body: empty())),
          isTrue);
      expect(
          a.eqIgnoringCv(WhileStatement(
              test: one(),
              body: Statement.emptyStatement(const EmptyStatement(cv: 'z')))),
          isTrue);
    });

    test('with_statement', () {
      final a = WithStatement(object: one(), body: empty());
      expect(a, WithStatement(object: one(), body: empty()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('WithStatement'));
      expect(a == WithStatement(object: two(), body: empty()), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(WithStatement(cv: 'z', object: one(), body: empty())),
          isTrue);
      expect(
          a.eqIgnoringCv(WithStatement(
              object: one(),
              body: Statement.emptyStatement(const EmptyStatement(cv: 'z')))),
          isTrue);
    });

    test('do_while_statement', () {
      final a = DoWhileStatement(body: empty(), test: one());
      expect(a, DoWhileStatement(body: empty(), test: one()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('DoWhileStatement'));
      expect(a == DoWhileStatement(body: empty(), test: two()), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(DoWhileStatement(cv: 'z', body: empty(), test: one())),
          isTrue);
      expect(
          a.eqIgnoringCv(DoWhileStatement(
              body: Statement.emptyStatement(const EmptyStatement(cv: 'z')),
              test: one())),
          isTrue);
    });

    test('for_statement', () {
      final a = ForStatement(
          init: ForInitExpression(one()),
          test: one(),
          update: one(),
          body: empty());
      expect(
          a,
          ForStatement(
              init: ForInitExpression(one()),
              test: one(),
              update: one(),
              body: empty()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ForStatement'));
      expect(a == ForStatement(body: empty()), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(ForStatement(
              cv: 'z',
              init: ForInitExpression(one()),
              test: one(),
              update: one(),
              body: empty())),
          isTrue);
      expect(a.eqIgnoringCv(ForStatement(body: empty())), isFalse);
    });

    test('for_inits', () {
      final d = ForInitDeclaration(VariableDeclaration(kind: VarKind.let));
      expect(d, ForInitDeclaration(VariableDeclaration(kind: VarKind.let)));
      expect(d.hashCode, d.hashCode);
      expect(d.toString(), contains('ForInitDeclaration'));
      final e = ForInitExpression(one());
      expect(e.toString(), contains('ForInitExpression'));
      expect(e.hashCode, e.hashCode);
      expect(d == e, isFalse);
      expect(d.eqIgnoringCv(e), isFalse);
      expect(
          d.eqIgnoringCv(ForInitDeclaration(
              VariableDeclaration(cv: 'z', kind: VarKind.let))),
          isTrue);
      expect(e.eqIgnoringCv(ForInitExpression(one())), isTrue);
      expect(e.eqIgnoringCv(ForInitExpression(two())), isFalse);
    });

    test('for_in_statement', () {
      final a = ForInStatement(
          left: ForInitExpression(one()), right: two(), body: empty());
      expect(
          a,
          ForInStatement(
              left: ForInitExpression(one()), right: two(), body: empty()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ForInStatement'));
      expect(
          a ==
              ForInStatement(
                  left: ForInitExpression(one()), right: one(), body: empty()),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(ForInStatement(
              cv: 'z',
              left: ForInitExpression(one()),
              right: two(),
              body: empty())),
          isTrue);
      expect(
          a.eqIgnoringCv(ForInStatement(
              left: ForInitExpression(two()), right: two(), body: empty())),
          isFalse);
    });

    test('for_of_statement', () {
      final a = ForOfStatement(
          left: ForInitExpression(one()), right: two(), body: empty());
      expect(
          a,
          ForOfStatement(
              left: ForInitExpression(one()), right: two(), body: empty()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ForOfStatement'));
      expect(
          a ==
              ForOfStatement(
                  left: ForInitExpression(one()), right: one(), body: empty()),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(ForOfStatement(
              cv: 'z',
              left: ForInitExpression(one()),
              right: two(),
              body: empty())),
          isTrue);
      expect(
          a.eqIgnoringCv(ForOfStatement(
              left: ForInitExpression(one()),
              right: two(),
              body: Statement.emptyStatement(const EmptyStatement(cv: 'z')))),
          isTrue);
    });

    test('return_statement', () {
      final a = ReturnStatement(argument: one());
      expect(a, ReturnStatement(argument: one()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ReturnStatement'));
      expect(a == const ReturnStatement(), isFalse);
      expect(a == one(), isFalse);
      expect(a.eqIgnoringCv(ReturnStatement(cv: 'z', argument: one())), isTrue);
      expect(a.eqIgnoringCv(const ReturnStatement()), isFalse);
    });

    test('break_statement', () {
      const a = BreakStatement(label: Identifier(name: 'l'));
      expect(a, const BreakStatement(label: Identifier(name: 'l')));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('BreakStatement'));
      expect(a == const BreakStatement(), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(
              const BreakStatement(cv: 'z', label: Identifier(name: 'l'))),
          isTrue);
      expect(a.eqIgnoringCv(const BreakStatement()), isFalse);
    });

    test('continue_statement', () {
      const a = ContinueStatement(label: Identifier(name: 'l'));
      expect(a, const ContinueStatement(label: Identifier(name: 'l')));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ContinueStatement'));
      expect(a == const ContinueStatement(), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(
              const ContinueStatement(cv: 'z', label: Identifier(name: 'l'))),
          isTrue);
      expect(a.eqIgnoringCv(const ContinueStatement()), isFalse);
    });

    test('labeled_statement', () {
      final a =
          LabeledStatement(label: const Identifier(name: 'l'), body: empty());
      expect(a,
          LabeledStatement(label: const Identifier(name: 'l'), body: empty()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('LabeledStatement'));
      expect(
          a ==
              LabeledStatement(
                  label: const Identifier(name: 'm'), body: empty()),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(LabeledStatement(
              cv: 'z', label: const Identifier(name: 'l'), body: empty())),
          isTrue);
      expect(
          a.eqIgnoringCv(LabeledStatement(
              label: const Identifier(name: 'l'),
              body: Statement.emptyStatement(const EmptyStatement(cv: 'z')))),
          isTrue);
    });

    test('throw_statement', () {
      final a = ThrowStatement(argument: one());
      expect(a, ThrowStatement(argument: one()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('ThrowStatement'));
      expect(a == ThrowStatement(argument: two()), isFalse);
      expect(a == one(), isFalse);
      expect(a.eqIgnoringCv(ThrowStatement(cv: 'z', argument: one())), isTrue);
      expect(a.eqIgnoringCv(ThrowStatement(argument: two())), isFalse);
    });

    test('switch_statement', () {
      final arm = SwitchCase(test: one(), consequent: [empty()]);
      final a = SwitchStatement(discriminant: one(), cases: [arm]);
      expect(a, SwitchStatement(discriminant: one(), cases: [arm]));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('SwitchStatement'));
      expect(a == SwitchStatement(discriminant: two(), cases: [arm]), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(
              SwitchStatement(cv: 'z', discriminant: one(), cases: [arm])),
          isTrue);
      expect(a.eqIgnoringCv(SwitchStatement(discriminant: one())), isFalse);
    });

    test('switch_case', () {
      final a = SwitchCase(test: one(), consequent: [empty()]);
      expect(a, SwitchCase(test: one(), consequent: [empty()]));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('SwitchCase'));
      expect(a == SwitchCase(consequent: [empty()]), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(
              SwitchCase(cv: 'z', test: one(), consequent: [empty()])),
          isTrue);
      expect(a.eqIgnoringCv(SwitchCase(consequent: [empty()])), isFalse);
    });

    test('try_statement', () {
      final h = CatchClause(
          param: const Identifier(name: 'e'), body: const BlockStatement());
      final a = TryStatement(
          block: const BlockStatement(),
          handler: h,
          finalizer: const BlockStatement());
      expect(
          a,
          TryStatement(
              block: const BlockStatement(),
              handler: h,
              finalizer: const BlockStatement()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('TryStatement'));
      expect(
          a ==
              TryStatement(
                  block: const BlockStatement(),
                  finalizer: const BlockStatement()),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(TryStatement(
              cv: 'z',
              block: const BlockStatement(),
              handler: h,
              finalizer: const BlockStatement())),
          isTrue);
      expect(
          a.eqIgnoringCv(
              TryStatement(block: const BlockStatement(), handler: h)),
          isFalse);
    });

    test('catch_clause', () {
      const a =
          CatchClause(param: Identifier(name: 'e'), body: BlockStatement());
      expect(
          a,
          const CatchClause(
              param: Identifier(name: 'e'), body: BlockStatement()));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('CatchClause'));
      expect(a == const CatchClause(body: BlockStatement()), isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(const CatchClause(
              cv: 'z', param: Identifier(name: 'e'), body: BlockStatement())),
          isTrue);
      expect(
          a.eqIgnoringCv(const CatchClause(
              param: Identifier(name: 'f'), body: BlockStatement())),
          isFalse);
    });

    test('empty_statement', () {
      const a = EmptyStatement();
      expect(a, const EmptyStatement());
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('EmptyStatement'));
      expect(a == const EmptyStatement(cv: 'z'), isFalse);
      expect(a == one(), isFalse);
      expect(a.eqIgnoringCv(const EmptyStatement(cv: 'z')), isTrue);
    });

    test('debugger_statement', () {
      const a = DebuggerStatement();
      expect(a, const DebuggerStatement());
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('DebuggerStatement'));
      expect(a == const DebuggerStatement(cv: 'z'), isFalse);
      expect(a == one(), isFalse);
      expect(a.eqIgnoringCv(const DebuggerStatement(cv: 'z')), isTrue);
    });
  });

  group('program_values', () {
    test('program', () {
      final a = Program(
          cv: 'p.1', version: EsVersion.es2025, sourceType: SourceType.module);
      expect(
          a,
          Program(
              cv: 'p.1',
              version: EsVersion.es2025,
              sourceType: SourceType.module));
      expect(a.hashCode, a.hashCode);
      expect(a.toString(), contains('Program'));
      expect(
          a ==
              Program(version: EsVersion.es2025, sourceType: SourceType.script),
          isFalse);
      expect(a == one(), isFalse);
      expect(
          a.eqIgnoringCv(Program(
              cv: 'other',
              version: EsVersion.es2025,
              sourceType: SourceType.module)),
          isTrue);
      expect(
          a.eqIgnoringCv(
              Program(version: EsVersion.es5, sourceType: SourceType.module)),
          isFalse);
    });

    test('program_items', () {
      final s = StatementItem(Statement.emptyStatement(const EmptyStatement()));
      expect(
          s, StatementItem(Statement.emptyStatement(const EmptyStatement())));
      expect(s.hashCode, s.hashCode);
      expect(s.toString(), contains('StatementItem'));
      final d = DeclarationItem(VariableDeclaration(kind: VarKind.let));
      expect(d.toString(), contains('DeclarationItem'));
      expect(d.hashCode, d.hashCode);
      expect(s == d, isFalse);
      expect(s.eqIgnoringCv(d), isFalse);
      expect(
          s.eqIgnoringCv(StatementItem(
              Statement.emptyStatement(const EmptyStatement(cv: 'z')))),
          isTrue);
      expect(
          d.eqIgnoringCv(
              DeclarationItem(VariableDeclaration(cv: 'z', kind: VarKind.let))),
          isTrue);
    });

    test('source_type_wire_error', () {
      expect(() => SourceType.fromWire('script'),
          throwsA(isA<AstFormatException>()));
    });
  });
}

NumericLiteral one() => const NumericLiteral(value: 1, raw: '1');
NumericLiteral two() => const NumericLiteral(value: 2, raw: '2');
