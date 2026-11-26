/// Mirror of the reference crate's `declaration.rs` test module.
library;

import 'dart:convert';

import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:test/test.dart';

Declaration roundtrip(Declaration d) =>
    Declaration.fromJson(jsonDecode(jsonEncode(d.toJson())));

String typeTag(Declaration d) =>
    (jsonDecode(jsonEncode(d.toJson())) as Map<String, Object?>)['type']
        as String;

Expression lit(double n) => NumericLiteral(
    value: n, raw: n == n.truncateToDouble() ? '${n.toInt()}' : '$n');

Identifier id(String name) => Identifier(name: name);

StringLiteral src(String v) => StringLiteral(value: v, raw: '"$v"');

ExportSpecifier spec(String local, String exported) =>
    ExportSpecifier(local: id(local), exported: id(exported));

Expression numDefault(double value, String raw) =>
    NumericLiteral(value: value, raw: raw);

void main() {
  test('variable_declaration_let_roundtrips', () {
    final d = VariableDeclaration(
      cv: 'vd.1',
      kind: VarKind.let,
      declarations: [
        VariableDeclarator(
          cv: 'vdr.1',
          id: IdentifierBinding(id('i')),
          init: lit(0),
        )
      ],
    );
    expect(roundtrip(d), d);
    expect(typeTag(d), 'VariableDeclaration');
  });

  test('every_var_kind_roundtrips_with_correct_string', () {
    for (final entry in [
      (VarKind.var_, 'var'),
      (VarKind.let, 'let'),
      (VarKind.const_, 'const'),
    ]) {
      final json = jsonEncode(entry.$1.wire);
      expect(json, '"${entry.$2}"');
      expect(VarKind.fromWire(entry.$2), entry.$1);
    }
  });

  test('variable_declarator_serializes_with_type_tag', () {
    // ESTree gives VariableDeclarator its own "type".
    const v = VariableDeclarator(
      id: IdentifierBinding(Identifier(name: 'x')),
    );
    final json = jsonEncode(v.toJson());
    expect(json.contains('"type":"VariableDeclarator"'), isTrue);
  });

  test('variable_declarator_without_init_omits_field', () {
    // `let x;` — no init.
    const v = VariableDeclarator(
      id: IdentifierBinding(Identifier(name: 'x')),
    );
    final json = jsonEncode(v.toJson());
    expect(json.contains('"init"'), isFalse);
  });

  test('function_declaration_roundtrips', () {
    // function f(x) { return x; }
    final d = FunctionDeclaration(
      cv: 'fd.1',
      id: id('f'),
      params: [IdentifierParam(id('x'))],
      body: BlockStatement(body: [
        Statement.returnStatement(ReturnStatement(argument: ident('x')))
      ]),
      generator: false,
      isAsync: false,
    );
    expect(roundtrip(d), d);
    expect(typeTag(d), 'FunctionDeclaration');
  });

  test('function_declaration_is_async_serializes_as_async_in_json', () {
    final d = FunctionDeclaration(
      id: id('f'),
      params: const [],
      body: const BlockStatement(),
      generator: false,
      isAsync: true,
    );
    final json = jsonEncode(d.toJson());
    expect(json.contains('"async":true'), isTrue);
    expect(json.contains('"isAsync"'), isFalse);
    final back =
        FunctionDeclaration.fromJson(jsonDecode(json) as Map<String, Object?>);
    expect(back.isAsync, isTrue);
  });

  test('function_declaration_generator_flag', () {
    final d = FunctionDeclaration(
      id: id('gen'),
      params: const [],
      body: const BlockStatement(),
      generator: true,
      isAsync: false,
    );
    final json = jsonEncode(d.toJson());
    expect(json.contains('"generator":true'), isTrue);
    final back =
        FunctionDeclaration.fromJson(jsonDecode(json) as Map<String, Object?>);
    expect(back.generator, isTrue);
  });

  test('class_declaration_roundtrips_with_type_tag', () {
    // `class C extends B { m() {} }`.
    final d = ClassDeclaration(
      cv: 'cd.1',
      id: id('C'),
      superClass: ident('B'),
      body: [
        MethodMember(MethodDefinition(
          key: IdentifierKey(id('m')),
          kind: MethodKind.method,
          value: const FunctionExpression(
            body: BlockStatement(),
            generator: false,
            isAsync: false,
          ),
          computed: false,
          isStatic: false,
        ))
      ],
    );
    expect(typeTag(d), 'ClassDeclaration');
    expect(roundtrip(d), d);
  });

  test('class_declaration_serializes_superclass_camelcase', () {
    final withHeritage = ClassDeclaration(
      id: id('C'),
      superClass: ident('B'),
    );
    final json = jsonEncode(withHeritage.toJson());
    expect(json.contains('"superClass"'), isTrue);
    expect(json.contains('super_class'), isFalse);

    final without = ClassDeclaration(id: id('C'));
    final json2 = jsonEncode(without.toJson());
    expect(json2.contains('superClass'), isFalse);
  });

  test('import_declaration_all_specifier_kinds_roundtrip', () {
    // `import def, * as ns, { a, b as c } from "y"`.
    final d = Declaration.importDeclaration(ImportDeclaration(
      specifiers: [
        DefaultImport(id('def')),
        NamespaceImport(id('ns')),
        NamedImport(imported: id('a'), local: id('a')),
        NamedImport(imported: id('b'), local: id('c')),
      ],
      source: src('y'),
    ));
    expect(roundtrip(d), d);
    expect(typeTag(d), 'ImportDeclaration');

    final json = jsonEncode(d.toJson());
    expect(json.contains('"ImportDefaultSpecifier"'), isTrue);
    expect(json.contains('"ImportNamespaceSpecifier"'), isTrue);
    expect(json.contains('"ImportSpecifier"'), isTrue);
  });

  test('side_effect_import_has_empty_specifiers', () {
    // `import "y";` binds nothing.
    final d =
        Declaration.importDeclaration(ImportDeclaration(source: src('y')));
    expect(roundtrip(d), d);
    final decl = d as ImportDeclaration;
    expect(decl.specifiers, isEmpty);
    expect(decl.source.value, 'y');
  });

  test('export_named_specifiers_reexport_roundtrip', () {
    // `export { a, b as c } from "y"`.
    final d = Declaration.exportNamedDeclaration(ExportNamedDeclaration(
      specifiers: [spec('a', 'a'), spec('b', 'c')],
      source: src('y'),
    ));
    expect(roundtrip(d), d);
    expect(typeTag(d), 'ExportNamedDeclaration');
    final json = jsonEncode(d.toJson());
    expect(json.contains('"ExportSpecifier"'), isTrue);
  });

  test('export_declaration_wraps_inner_declaration_roundtrip', () {
    // `export const x = 1;`.
    final inner = VariableDeclaration(
      kind: VarKind.const_,
      declarations: [
        VariableDeclarator(
          id: IdentifierBinding(id('x')),
          init: ident('y'),
        )
      ],
    );
    final d = Declaration.exportNamedDeclaration(ExportNamedDeclaration(
      declaration: inner,
    ));
    expect(roundtrip(d), d);
    final e = d as ExportNamedDeclaration;
    expect(e.specifiers, isEmpty);
    expect(e.source, isNull);
    expect(e.declaration, isA<VariableDeclaration>());
  });

  test('export_default_expression_roundtrip', () {
    // `export default x;`.
    final d = Declaration.exportDefaultDeclaration(
        ExportDefaultDeclaration(declaration: DefaultExpression(ident('x'))));
    expect(roundtrip(d), d);
    expect(typeTag(d), 'ExportDefaultDeclaration');
  });

  test('export_all_declaration_roundtrip', () {
    // `export * from "y";`.
    final d = Declaration.exportAllDeclaration(
        ExportAllDeclaration(source: src('y')));
    expect(roundtrip(d), d);
    expect(typeTag(d), 'ExportAllDeclaration');
    final e = d as ExportAllDeclaration;
    expect(e.exported, isNull);
    expect(e.source.value, 'y');
  });

  test('default_param_roundtrips_and_untagged_discriminates', () {
    // `function f(a, b = 1) {}` — the untagged FunctionParam must
    // tell the shapes apart by `name` / `argument` / `left`+`right`.
    final d = FunctionDeclaration(
      id: id('f'),
      params: [
        IdentifierParam(id('a')),
        AssignmentParam(AssignmentPattern(
          left: id('b'),
          right: numDefault(1, '1'),
        )),
      ],
      body: const BlockStatement(),
      generator: false,
      isAsync: false,
    );

    final json = jsonEncode(d.toJson());
    expect(json.contains('"left"'), isTrue);
    expect(json.contains('"right"'), isTrue);

    final back =
        FunctionDeclaration.fromJson(jsonDecode(json) as Map<String, Object?>);
    expect(back, d);
    expect(back.params[0], isA<IdentifierParam>());
    expect(back.params[1], isA<AssignmentParam>());
  });

  test('default_param_accessors_reach_name_and_expr', () {
    final p = AssignmentParam(AssignmentPattern(
      left: id('a'),
      right: numDefault(2, '2'),
    ));

    expect(p.bindingIdentifier.name, 'a');
    expect(p.defaultValue, isNotNull);

    // A plain identifier has no default.
    const plain = IdentifierParam(Identifier(name: 'x'));
    expect(plain.defaultValue, isNull);

    // (The reference also exercises binding_identifier_mut /
    // default_value_mut in-place rewrites; Dart nodes are immutable
    // value types, so passes rebuild instead — no mut twins exist.)
  });
}

Expression ident(String name) => Identifier(name: name);
