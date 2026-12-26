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
//
// Slice B1 added five more forms:
//
//   rule                      source that did not parse
//   ------------------------  ---------------------------------------
//   call / member_expression  f<T>(x), new Set<string>()
//   type_member               { a: string; b: number }, { a, b }
//   union / intersection      type X = | A | B
//   property_name, member     { default: 1 }, x.new, { new: number }
//   array_type                (typeof X)[number], T["k"], T[K][]
//
// `a < b > (c)` is read as tsc reads it, a call with type argument `b`;
// `a < b > c` and `a < b && c > (d)` stay comparisons.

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

/// The rule names of [node]'s direct child nodes, in order.
List<String> _childRules(ASTNode node) => [
      for (final child in node.children)
        if (child is ASTNode) child.ruleName,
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

  group('ts5.8 grammar gaps (#21879 slice B1): new forms', () {
    test('type arguments on new', () {
      final news =
          _findNodes(_parse('new Set<string>();'), 'member_expression').where(
        (node) =>
            node.children.first is Token &&
            (node.children.first as Token).value == 'new',
      );
      expect(
        news.any((node) => _childRules(node).contains('type_arguments')),
        isTrue,
      );
      final ast = _parse('new Map<number, number>();');
      expect(_findNodes(ast, 'type_arguments'), hasLength(1));
      expect(_allTokens(ast, 'type_argument_list'), [',']);
    });

    test('type arguments on a call', () {
      final calls = _findNodes(_parse('f<T>(x);'), 'call_expression');
      expect(calls, hasLength(1));
      final rules = _childRules(calls.single);
      expect(rules.sublist(rules.length - 2), ['type_arguments', 'arguments']);
    });

    test('a < b > (c) reads as tsc reads it: a call with type argument b', () {
      final ast = _parse('a < b > (c);');
      final calls = _findNodes(ast, 'call_expression');
      expect(calls, hasLength(1));
      expect(_childRules(calls.single), contains('type_arguments'));
      expect(_allTokens(ast, 'relational_expression'), isNot(contains('< >')));
    });

    test('type members end with ; or , and the last may omit it', () {
      expect(
        _allTokens(_parse('let t: { a: string; b: number };'), 'type_member'),
        [';', ''],
      );
      expect(
        _allTokens(_parse('let u: { a: string, b: number };'), 'type_member'),
        [',', ''],
      );
    });

    test('a leading | or & in unions and intersections', () {
      expect(
        _allTokens(_parse('type X = | A | B;'), 'union_type'),
        contains('| |'),
      );
      expect(
        _allTokens(_parse('type Y = & A & B;'), 'intersection_type'),
        contains('& &'),
      );
    });

    test('reserved words as property names', () {
      expect(
        _allTokens(
          _parse('let o = { default: false, new: 1 };'),
          'reserved_word',
        ),
        ['default', 'new'],
      );
      expect(
        _allTokens(_parse('x.default; y.new;'), 'reserved_word'),
        ['default', 'new'],
      );
      expect(
        _allTokens(
          _parse('interface I { default: string; delete(): void }'),
          'reserved_word',
        ),
        ['default', 'delete'],
      );
      final ast = _parse('let t: { new: number };');
      expect(_allTokens(ast, 'reserved_word'), ['new']);
      expect(_findNodes(ast, 'construct_signature'), isEmpty);
    });

    test('indexed access types', () {
      final indexed =
          _findNodes(_parse('type A = (typeof X)[number];'), 'array_type')
              .where((node) => _childRules(node).contains('type_expression'))
              .toList();
      expect(indexed, hasLength(1));
      expect(_tokens(indexed.single), '[ ]');
      expect(
        _findNodes(_parse('type B = T["k"];'), 'literal_type'),
        hasLength(1),
      );
      expect(
        _allTokens(_parse('type C = T[K][];'), 'array_type'),
        contains('[ ] [ ]'),
      );
    });

    test('the member of a mapped type may end with ;', () {
      final ast = _parse('type M = { [K in T]: X; };');
      final mapped = _findNodes(ast, 'mapped_type');
      expect(mapped, hasLength(1));
      expect(_tokens(mapped.single), endsWith('; }'));
      expect(_findNodes(ast, 'object_type'), isEmpty);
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

    test('comparisons that are not calls', () {
      final ast = _parse('a < b > c;');
      expect(_findNodes(ast, 'type_arguments'), isEmpty);
      expect(_findNodes(ast, 'call_expression'), isEmpty);
      expect(_allTokens(ast, 'relational_expression'), contains('< >'));
      expect(
        _findNodes(_parse('a < b && c > (d);'), 'type_arguments'),
        isEmpty,
      );
    });

    test('nested generic calls', () {
      expect(
        _findNodes(_parse('f<Array<number> >(x);'), 'type_arguments'),
        hasLength(2),
      );
      final ast = _parse('f<Map<string, Set<Array<T> > > >(x);');
      expect(_findNodes(ast, 'type_arguments'), hasLength(4));
      expect(_findNodes(ast, 'call_expression'), hasLength(1));
    });

    // Flat lists of comparisons parse at any practical length. Each
    // `a < b` could start a type argument list, and without the grammar's
    // fast-fail check each later one nested inside the one before, so the
    // rule depth grew with the length of the list. n items must give n
    // comparisons and no type arguments; a chain of n names joined by `<`
    // must give one comparison with n - 1 operators.
    for (final n in [50, 200]) {
      test('flat lists of $n comparisons', () {
        final pairs = List.filled(n, 'a < b').join(', ');
        final items = List.generate(n, (k) => 'i < $k').join(', ');
        for (final source in ['f($pairs);', 'x = [$items];']) {
          final ast = _parse(source);
          expect(_findNodes(ast, 'type_arguments'), isEmpty);
          expect(
            _allTokens(ast, 'relational_expression').where((t) => t == '<'),
            hasLength(n),
          );
        }
        final chain = _parse('x = ${List.filled(n, 'a').join(' < ')};');
        expect(_findNodes(chain, 'type_arguments'), isEmpty);
        expect(
          _allTokens(chain, 'relational_expression'),
          contains(List.filled(n - 1, '<').join(' ')),
        );
      });
    }

    test('a mapped type without a separator', () {
      final ast = _parse('type M = { [K in T]: X };');
      expect(_findNodes(ast, 'mapped_type'), hasLength(1));
      expect(_findNodes(ast, 'object_type'), isEmpty);
    });

    test('a quoted property name stays a STRING', () {
      final ast = _parse('x = { "default": 1 };');
      expect(_findNodes(ast, 'reserved_word'), isEmpty);
      final names = _findNodes(ast, 'property_name');
      expect(names, hasLength(1));
      expect((names.single.children.first as Token).type, 'STRING');
    });

    test('still rejects members with no separator and a string after a dot',
        () {
      for (final source in ['let t: { a: string b: number };', 'x."new";']) {
        expect(
          () => _parse(source),
          throwsA(isA<TypescriptParseException>()),
          reason: source,
        );
      }
    });
  });
}
