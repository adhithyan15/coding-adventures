// ts5.8 grammar gaps (#21879).
//
// The grammar parser is an ordered-choice packrat PEG: an alternation
// commits to the FIRST alternative that matches and never comes back when
// a later token fails. Contextual words such as `keyof`, `readonly`,
// `infer`, `type` and `as` lex as NAME, so a rule that accepts a bare NAME
// matches a prefix of the form that starts with the word. ts5.8.grammar
// had six gaps of that kind or of plain omission; the compiled
// _grammar_ts5_8.dart is regenerated from the fixed grammar:
//
//   rule                  source that did not parse
//   --------------------  ------------------------------------
//   primary_type          keyof T, readonly T[], infer U
//   conditional_type      T extends U ? X : Y
//   import/export spec.   { type X }, { type X as Y }
//   typed_parameter_list  f(a, b,)
//   call_expression       super(1)
//   ts_as_expression      x as const, x as unknown as T
//
// The second group checks the forms the new ordering must keep:
// `{ type }` and `{ type as t }` still import a binding NAMED `type`, a
// rest parameter still follows a comma, and generic array types and
// unions still parse.

import 'package:coding_adventures_typescript_parser/coding_adventures_typescript_parser.dart';
import 'package:test/test.dart';

ASTNode _parse(String source) => parseTypescript(source, version: 'ts5.8');

/// Every node whose rule is [ruleName], depth first.
List<ASTNode> _findNodes(ASTNode node, String ruleName) => [
      if (node.ruleName == ruleName) node,
      for (final child in node.children)
        if (child is ASTNode) ..._findNodes(child, ruleName),
    ];

/// The values of [node]'s direct token children, joined by spaces.
String _tokens(ASTNode node) => [
      for (final child in node.children)
        if (child is Token) child.value,
    ].join(' ');

/// [_tokens] of every [ruleName] node in [ast].
List<String> _allTokens(ASTNode ast, String ruleName) => [
      for (final node in _findNodes(ast, ruleName)) _tokens(node),
    ];

/// True if some [ruleName] node's first child is the token [first].
bool _someStartsWith(ASTNode ast, String ruleName, String first) =>
    _findNodes(ast, ruleName).any(
      (node) =>
          node.children.first is Token &&
          (node.children.first as Token).value == first,
    );

void main() {
  group('ts5.8 grammar gaps (#21879): new forms', () {
    test('keyof type operator', () {
      expect(
        _someStartsWith(_parse('let k: keyof T;'), 'primary_type', 'keyof'),
        isTrue,
      );
    });

    test('readonly array type', () {
      expect(
        _someStartsWith(
          _parse('let m: readonly number[];'),
          'primary_type',
          'readonly',
        ),
        isTrue,
      );
    });

    test('the extends form of conditional_type, with infer', () {
      final ast = _parse('type A<T> = T extends Array<infer U> ? U : never;');
      expect(_allTokens(ast, 'conditional_type'), contains('extends ? :'));
      expect(_allTokens(ast, 'primary_type'), contains('infer U'));
    });

    test('type-only import specifiers', () {
      expect(
        _allTokens(
          _parse('import { type X, y } from "z";'),
          'import_specifier',
        ),
        ['type X', 'y'],
      );
      expect(
        _allTokens(
          _parse('import { type X as Y } from "z";'),
          'import_specifier',
        ),
        ['type X as Y'],
      );
    });

    test('type-only export specifiers', () {
      expect(_allTokens(_parse('export { type X, y };'), 'export_specifier'), [
        'type X',
        'y',
      ]);
    });

    test('a trailing comma after the last typed parameter', () {
      final list = _findNodes(
        _parse('function f(a: number, b: string,) {}'),
        'typed_parameter_list',
      ).single;
      expect(_findNodes(list, 'typed_parameter'), hasLength(2));
      expect((list.children.last as Token).value, ',');
    });

    test('super(...) is a call_expression', () {
      final ast = _parse('class A extends B { constructor() { super(1); } }');
      expect(_someStartsWith(ast, 'call_expression', 'super'), isTrue);
    });

    test('as const', () {
      expect(
        _allTokens(_parse('const a = [1, 2] as const;'), 'ts_as_expression'),
        ['as const'],
      );
    });

    test('an as chain', () {
      final node = _findNodes(
        _parse('const a = b as unknown as C;'),
        'ts_as_expression',
      ).single;
      expect(_tokens(node), 'as as');
      expect(
        node.children.whereType<ASTNode>().where(
              (c) => c.ruleName == 'type_expression',
            ),
        hasLength(2),
      );
    });
  });

  group('ts5.8 grammar gaps (#21879): kept forms', () {
    test('a binding named type still imports', () {
      expect(
        _allTokens(_parse('import { type } from "z";'), 'import_specifier'),
        ['type'],
      );
    });

    test('a binding named type with an alias still imports', () {
      expect(
        _allTokens(
          _parse('import { type as t } from "z";'),
          'import_specifier',
        ),
        ['type as t'],
      );
    });

    test('a rest parameter after a comma', () {
      expect(
        _findNodes(_parse('function f(a, ...r) {}'), 'rest_typed_parameter'),
        hasLength(1),
      );
    });

    test('generic array types', () {
      final ast = _parse('let z: Foo<Bar>[];');
      expect(
        [
          for (final ref in _findNodes(ast, 'type_reference'))
            (ref.children.first as Token).value,
        ],
        ['Foo', 'Bar'],
      );
      expect(_findNodes(ast, 'type_arguments'), hasLength(1));
    });

    test('union types', () {
      expect(
        _allTokens(_parse('let u: A | B | C;'), 'union_type'),
        contains('| |'),
      );
    });
  });
}
