/// Extras (not reference mirrors): round-trips for node types the
/// reference suite never serializes, plus malformed-JSON rejection
/// for every decode helper and unknown-tag arm.
library;

import 'dart:convert';

import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:test/test.dart';

Expression rt(Expression e) =>
    Expression.fromJson(jsonDecode(e.toJsonString()));

void main() {
  group('uncovered_nodes_roundtrip', () {
    test('regexp_update_new_sequence_yield_await', () {
      const re = RegExpLiteral(cv: 're.1', pattern: r'\d+', flags: 'gi');
      expect(rt(re), re);
      const u = UpdateExpression(
          operator: UpdateOperator.decrement,
          prefix: false,
          argument: Identifier(name: 'i'));
      expect(rt(u), u);
      const n = NewExpression(
          callee: Identifier(name: 'C'),
          arguments: [NumericLiteral(value: 1, raw: '1')]);
      expect(rt(n), n);
      const s = SequenceExpression(expressions: [
        NumericLiteral(value: 1, raw: '1'),
        NumericLiteral(value: 2, raw: '2'),
      ]);
      expect(rt(s), s);
      const y = YieldExpression(delegate: true);
      expect(rt(y), y);
      const a = AwaitExpression(argument: Identifier(name: 'p'));
      expect(rt(a), a);
    });

    test('optionals_and_chain', () {
      const om = OptionalMemberExpression(
        object: Identifier(name: 'o'),
        property: Identifier(name: 'p'),
        computed: false,
      );
      expect(rt(om), om);
      const oc = OptionalCallExpression(
          callee: Identifier(name: 'f'), arguments: [Identifier(name: 'x')]);
      expect(rt(oc), oc);
      const c = ChainExpression(expression: oc);
      expect(rt(c), c);
    });

    test('tagged_template', () {
      final t = TaggedTemplateExpression(
        cv: 'tt.1',
        tag: const Identifier(name: 'tag'),
        quasi: TemplateLiteral(
            quasis: const [TemplateElement(raw: 'x', cooked: 'x', tail: true)]),
      );
      expect(rt(t), t);
    });

    test('rest_param', () {
      final p = RestParam(
          const RestElement(cv: 'r.1', argument: Identifier(name: 'rest')));
      final json = jsonEncode(p.toJson());
      expect(FunctionParam.fromJson(jsonDecode(json)), p);
    });

    test('namespace_import_eq', () {
      const a = NamespaceImport(Identifier(name: 'ns'));
      const b = NamespaceImport(Identifier(name: 'ns'));
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
          a.eqIgnoringCv(
              const NamespaceImport(Identifier(cv: 'z', name: 'ns'))),
          isTrue);
      expect(a.eqIgnoringCv(const NamespaceImport(Identifier(name: 'm'))),
          isFalse);
    });

    test('default_function_and_class', () {
      final f = DefaultFunction(FunctionDeclaration(
        id: const Identifier(name: 'f'),
        body: const BlockStatement(),
        generator: false,
        isAsync: false,
      ));
      expect(ExportDefaultKind.fromJson(jsonDecode(jsonEncode(f.toJson()))), f);
      expect(f.hashCode, f.hashCode);
      final c = DefaultClass(const ClassDeclaration(id: Identifier(name: 'C')));
      expect(ExportDefaultKind.fromJson(jsonDecode(jsonEncode(c.toJson()))), c);
      expect(c.hashCode, c.hashCode);
      expect(c.toString(), contains('DefaultClass'));
    });

    test('export_all_with_exported', () {
      const e = ExportAllDeclaration(
        exported: Identifier(name: 'ns'),
        source: StringLiteral(value: 'y', raw: '"y"'),
      );
      final json = e.toJson();
      expect(json['exported'], isNotNull);
      expect(
          ExportAllDeclaration.fromJson(
              jsonDecode(jsonEncode(json)) as Map<String, Object?>),
          e);
    });

    test('literal_property_keys', () {
      const s = StringLiteralKey(StringLiteral(value: 'k', raw: '"k"'));
      expect(PropertyKey.fromJson(jsonDecode(jsonEncode(s.toJson()))), s);
      const n = NumericLiteralKey(NumericLiteral(value: 0, raw: '0'));
      expect(PropertyKey.fromJson(jsonDecode(jsonEncode(n.toJson()))), n);
    });

    test('method_definition_computed_static', () {
      // Covers the computed/isStatic == arms.
      const a = MethodDefinition(
        key: IdentifierKey(Identifier(name: 'm')),
        kind: MethodKind.method,
        value: FunctionExpression(
          body: BlockStatement(),
          generator: false,
          isAsync: false,
        ),
        computed: true,
        isStatic: true,
      );
      expect(
          a,
          const MethodDefinition(
            key: IdentifierKey(Identifier(name: 'm')),
            kind: MethodKind.method,
            value: FunctionExpression(
              body: BlockStatement(),
              generator: false,
              isAsync: false,
            ),
            computed: true,
            isStatic: true,
          ));
      expect(
          a ==
              const MethodDefinition(
                key: IdentifierKey(Identifier(name: 'm')),
                kind: MethodKind.method,
                value: FunctionExpression(
                  body: BlockStatement(),
                  generator: false,
                  isAsync: false,
                ),
                computed: false,
                isStatic: false,
              ),
          isFalse);
    });

    test('field_member_value', () {
      final f = FieldMember(PropertyDefinition(
        cv: 'f.1',
        key: const IdentifierKey(Identifier(name: 'x')),
        value: const NumericLiteral(value: 1, raw: '1'),
        computed: false,
        isStatic: false,
      ));
      expect(f.hashCode, f.hashCode);
      expect(f.toString(), contains('FieldMember'));
      expect(ClassMember.fromJson(jsonDecode(jsonEncode(f.toJson()))), f);
      expect(
          f.eqIgnoringCv(FieldMember(PropertyDefinition(
            key: const IdentifierKey(Identifier(name: 'x')),
            value: const NumericLiteral(value: 1, raw: '1'),
            computed: false,
            isStatic: false,
          ))),
          isTrue);
    });

    test('block_body_eq', () {
      const a = BlockBody(BlockStatement());
      expect(a.eqIgnoringCv(const BlockBody(BlockStatement(cv: 'z'))), isTrue);
    });

    test('declaration_item_program', () {
      final p = Program(
        version: EsVersion.es2025,
        sourceType: SourceType.module,
        body: [DeclarationItem(VariableDeclaration(kind: VarKind.const_))],
      );
      expect(Program.fromJsonString(p.toJsonString()), p);
    });
  });

  group('malformed_json_rejected', () {
    test('helper_type_errors', () {
      // cv must be a string.
      expect(
          () => Expression.fromJson(
              {'type': 'Identifier', 'cv': 42, 'name': 'x'}),
          throwsA(isA<AstFormatException>()));
      // bool fields reject non-bools.
      expect(
          () => Expression.fromJson({
                'type': 'UnaryExpression',
                'operator': '!',
                'prefix': 'yes',
                'argument': {'type': 'Identifier', 'name': 'x'}
              }),
          throwsA(isA<AstFormatException>()));
      // number fields reject non-numbers.
      expect(
          () => Expression.fromJson(
              {'type': 'NumericLiteral', 'value': 'x', 'raw': 'x'}),
          throwsA(isA<AstFormatException>()));
      // missing required keys.
      expect(() => Expression.fromJson({'type': 'Identifier'}),
          throwsA(isA<AstFormatException>()));
      expect(() => Expression.fromJson({'name': 'x'}),
          throwsA(isA<AstFormatException>()));
      expect(() => Expression.fromJson([]), throwsA(isA<AstFormatException>()));
      expect(() => Statement.fromJson([]), throwsA(isA<AstFormatException>()));
      expect(
          () => Declaration.fromJson([]), throwsA(isA<AstFormatException>()));
    });

    test('array_shape_errors', () {
      for (final bad in [
        '{"type":"CallExpression","callee":{"type":"Identifier","name":"f"},"arguments":{}}',
        '{"type":"ArrayExpression","elements":{}}',
        '{"type":"ObjectExpression","properties":{}}',
        '{"type":"FunctionExpression","params":{},"body":{"body":[]},"generator":false,"async":false}',
        '{"type":"ClassExpression","body":{}}',
        '{"type":"ArrowFunctionExpression","params":{},"body":{"type":"Identifier","name":"x"},"async":false}',
        '{"type":"TemplateLiteral","quasis":[],"expressions":{}}',
      ]) {
        expect(() => Expression.fromJson(jsonDecode(bad)),
            throwsA(isA<AstFormatException>()),
            reason: bad);
      }
      for (final bad in [
        '{"type":"BlockStatement","body":{}}',
        '{"type":"SwitchStatement","discriminant":{"type":"Identifier","name":"x"},"cases":{}}',
      ]) {
        expect(() => Statement.fromJson(jsonDecode(bad)),
            throwsA(isA<AstFormatException>()),
            reason: bad);
      }
      for (final bad in [
        '{"type":"VariableDeclaration","kind":"let","declarations":{}}',
        '{"type":"FunctionDeclaration","id":{"name":"f"},"params":{},"body":{"body":[]},"generator":false,"async":false}',
        '{"type":"ClassDeclaration","id":{"name":"C"},"body":{}}',
        '{"type":"ImportDeclaration","specifiers":{},"source":{"value":"y","raw":"\\"y\\""}}',
        '{"type":"ExportNamedDeclaration","specifiers":{}}',
      ]) {
        expect(() => Declaration.fromJson(jsonDecode(bad)),
            throwsA(isA<AstFormatException>()),
            reason: bad);
      }
      expect(
          () => SwitchCase.fromJson(jsonDecode('{"test":null,"consequent":{}}')
              as Map<String, Object?>),
          throwsA(isA<AstFormatException>()));
    });

    test('unknown_tags_rejected', () {
      expect(() => Expression.fromJson({'type': 'Nope'}),
          throwsA(isA<AstFormatException>()));
      expect(() => Statement.fromJson({'type': 'Nope'}),
          throwsA(isA<AstFormatException>()));
      expect(() => Declaration.fromJson({'type': 'Nope'}),
          throwsA(isA<AstFormatException>()));
      expect(() => ClassMember.fromJson({'type': 'Nope'}),
          throwsA(isA<AstFormatException>()));
      expect(() => ImportSpecifier.fromJson({'type': 'Nope'}),
          throwsA(isA<AstFormatException>()));
      expect(() => ProgramItem.fromJson({'type': 'Nope'}),
          throwsA(isA<AstFormatException>()));
    });

    test('template_cooked_wrong_type', () {
      expect(
          () => TemplateElement.fromJson(
              {'raw': 'a', 'cooked': 42, 'tail': true}),
          throwsA(isA<AstFormatException>()));
    });

    test('program_body_wrong_type', () {
      expect(
          () => Program.fromJsonString(
              '{"version":"es2025","sourceType":"Script","body":{}}'),
          throwsA(isA<AstFormatException>()));
    });

    test('missing_keys_rejected', () {
      // reqExpr missing-key arm.
      expect(
          () => Expression.fromJson({
                'type': 'AwaitExpression',
              }),
          throwsA(isA<AstFormatException>()));
      // reqField missing-key arm.
      expect(
          () => FunctionParam.fromJson({}), throwsA(isA<AstFormatException>()));
      // Untagged fallthrough with no usable shape.
      expect(
          () => PropertyKey.fromJson({}), throwsA(isA<AstFormatException>()));
    });
  });

  group('residue_roundtrips', () {
    test('spread_element_via_expression_dispatch', () {
      const s = SpreadElement(argument: Identifier(name: 'a'));
      expect(Expression.fromJson(jsonDecode(s.toJsonString())), s);
    });

    test('class_expression_with_id_and_superclass', () {
      const c = ClassExpression(
        id: Identifier(name: 'C'),
        superClass: Identifier(name: 'B'),
      );
      expect(Expression.fromJson(jsonDecode(c.toJsonString())), c);
    });

    test('rest_param_eq_true', () {
      const a = RestParam(RestElement(argument: Identifier(name: 'r')));
      expect(
          a.eqIgnoringCv(const RestParam(
              RestElement(cv: 'z', argument: Identifier(name: 'r')))),
          isTrue);
    });

    test('deep_nesting_fails_closed', () {
      // 5000-deep hostile maps: AstFormatException, never
      // StackOverflowError (direct maps and JSON text alike).
      Map<String, Object?> deep(int n) {
        Map<String, Object?> m = {'type': 'Identifier', 'name': 'x'};
        for (var i = 0; i < n; i++) {
          m = {
            'type': 'UnaryExpression',
            'operator': '!',
            'prefix': true,
            'argument': m,
          };
        }
        return m;
      }

      expect(() => Expression.fromJson(deep(5000)),
          throwsA(isA<AstFormatException>()));
      // Same via JSON text (built as a string: jsonEncode itself
      // recurses and would overflow first on a 5000-deep map).
      final open =
          '{"type":"UnaryExpression","operator":"!","prefix":true,"argument":';
      final text =
          '${open * 5000}{"type":"Identifier","name":"x"}${'}' * 5000}';
      expect(() => Expression.fromJsonString(text),
          throwsA(isA<AstFormatException>()));
      // Reasonable depth still parses.
      expect((Expression.fromJson(deep(100)) as UnaryExpression).operator,
          UnaryOperator.not);
    });

    test('cyclic_maps_fail_closed', () {
      // A hand-built cyclic decoded map (jsonDecode output is always
      // acyclic, but fromJson takes Maps directly).
      final m = <String, Object?>{
        'type': 'UnaryExpression',
        'operator': '!',
        'prefix': true,
      };
      m['argument'] = m;
      expect(() => Expression.fromJson(m), throwsA(isA<AstFormatException>()));
    });

    test('error_messages_stay_bounded', () {
      // A 6000-deep map as an offending value: the error message
      // must not render it (that alone would stack-overflow).
      Map<String, Object?> deep(int n) {
        Map<String, Object?> m = {'leaf': true};
        for (var i = 0; i < n; i++) {
          m = {'nest': m};
        }
        return m;
      }

      try {
        Expression.fromJson({
          'type': 'BooleanLiteral',
          'value': deep(6000),
        });
        fail('must throw');
      } on AstFormatException catch (e) {
        expect(e.message.length, lessThan(500));
      }
      // A 10KB tag string is truncated the same way.
      try {
        Expression.fromJson({'type': 'x' * 10000});
        fail('must throw');
      } on AstFormatException catch (e) {
        expect(e.message.length, lessThan(500));
      }
    });

    test('non_finite_numbers_rejected', () {
      // 1e400 decodes to Infinity; the reference can never emit it.
      expect(
          () => Expression.fromJsonString(
              '{"type":"NumericLiteral","value":1e400,"raw":"1e400"}'),
          throwsA(isA<AstFormatException>()));
      expect(
          () => Expression.fromJson({
                'type': 'NumericLiteral',
                'value': double.infinity,
                'raw': '1e400'
              }),
          throwsA(isA<AstFormatException>()));
      expect(
          () => Expression.fromJson(
              {'type': 'NumericLiteral', 'value': double.nan, 'raw': 'NaN'}),
          throwsA(isA<AstFormatException>()));
    });

    test('default_function_and_class_eq_true', () {
      final f = DefaultFunction(FunctionDeclaration(
        id: const Identifier(name: 'f'),
        body: const BlockStatement(),
        generator: false,
        isAsync: false,
      ));
      expect(
          f.eqIgnoringCv(DefaultFunction(FunctionDeclaration(
            cv: 'z',
            id: const Identifier(name: 'f'),
            body: const BlockStatement(),
            generator: false,
            isAsync: false,
          ))),
          isTrue);
      const c = DefaultClass(ClassDeclaration(id: Identifier(name: 'C')));
      expect(
          c.eqIgnoringCv(const DefaultClass(
              ClassDeclaration(cv: 'z', id: Identifier(name: 'C')))),
          isTrue);
    });
  });
}
