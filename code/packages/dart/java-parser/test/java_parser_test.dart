/// Mirror of the reference crate's test module.
library;

import 'package:coding_adventures_java_parser/java_parser.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:test/test.dart';

String nestedParenSource(int n) =>
    'class C { void m() { int x = ${'(' * n}1${')' * n}; } }';

void main() {
  group('reference', () {
    test('parses_basic_class', () {
      final ast = parseJava('class Hello { }', '21');
      expect(ast.ruleName, 'program');
    });

    test('all_supported_versions_load', () {
      for (final version in supportedJavaParserVersions) {
        final ast = parseJava('', version);
        expect(ast.ruleName, 'program', reason: 'version $version');
      }
    });

    test('unknown_version_returns_error', () {
      expect(
        () => parseJava('class Hello { }', '99'),
        throwsA(
          isA<ArgumentError>().having(
            (e) => e.message,
            'message',
            contains('99'),
          ),
        ),
      );
    });

    test('deeply_nested_input_fails_without_stack_overflow', () {
      // No threads in Dart; the entry-checked guard bounds recursion,
      // so this runs safely in-process.
      expect(() => parseJava(nestedParenSource(5000), '21'), throwsA(anything),
          reason:
              'deeply-nested input must fail with an error, not parse or crash');
    });

    test('reasonable_nesting_stays_under_the_cap', () {
      expect(() => parseJava(nestedParenSource(10), '21'), returnsNormally);
    });

    test('interface_with_generic_type_param_and_method_signature', () {
      final ast = parseJava('interface Shape<T> { T area(); }', '21');
      expect(
        findNodes(ast, 'interface_declaration'),
        isNotEmpty,
        reason: 'expected an interface_declaration node',
      );
      expect(
        findNodes(ast, 'type_parameters'),
        isNotEmpty,
        reason: 'expected a type_parameters node for <T>',
      );
      expect(
        findNodes(ast, 'interface_method_declaration').isNotEmpty ||
            findNodes(ast, 'method_declaration').isNotEmpty,
        isTrue,
        reason: 'expected a method-declaration-shaped node for `T area();`',
      );
    });

    test('class_with_extends_and_implements', () {
      final ast =
          parseJava('class Dog extends Animal implements Comparable { }', '21');
      expect(findNodes(ast, 'class_declaration'), isNotEmpty);
      final values = [
        for (final t in collectTokens(ast)) t.value,
      ];
      expect(values, contains('extends'), reason: 'expected `extends` keyword');
      expect(values, contains('implements'),
          reason: 'expected `implements` keyword');
    });

    test('generic_class_declaration_with_field', () {
      final ast = parseJava('class Box<T> { T value; }', '21');
      expect(findNodes(ast, 'class_declaration'), isNotEmpty);
      expect(
        findNodes(ast, 'type_parameters'),
        isNotEmpty,
        reason: 'expected a type_parameters node for <T>',
      );
      expect(findNodes(ast, 'field_declaration'), isNotEmpty);
    });

    test('lambda_expression_assigned_to_a_variable', () {
      final ast = parseJava(
        'class C { void m() { Runnable r = () -> System.out.println(1); } }',
        '21',
      );
      expect(
        findNodes(ast, 'lambda_expression'),
        isNotEmpty,
        reason: 'expected a lambda_expression node',
      );
    });

    test('try_catch_finally_with_throws_clause', () {
      final ast = parseJava(
        'class C { void m() throws java.io.IOException { try { m(); } catch (java.io.IOException e) { } finally { } } }',
        '21',
      );
      expect(findNodes(ast, 'try_statement'), isNotEmpty);
      expect(findNodes(ast, 'catch_clause'), isNotEmpty);
      expect(
        findNodes(ast, 'throws_clause'),
        isNotEmpty,
        reason: 'expected a throws_clause node on the method signature',
      );
    });

    test('annotation_on_a_method_declaration', () {
      final ast = parseJava(
        'class C { @Override public String toString() { return ""; } }',
        '21',
      );
      expect(
        findNodes(ast, 'annotation'),
        isNotEmpty,
        reason: 'expected an annotation node for @Override',
      );
      expect(findNodes(ast, 'method_declaration'), isNotEmpty);
    });

    test('enum_declaration_with_constants', () {
      final ast = parseJava('enum Color { RED, GREEN, BLUE }', '21');
      expect(
        findNodes(ast, 'enum_declaration'),
        isNotEmpty,
        reason: 'expected an enum_declaration node',
      );
    });

    test('varargs_and_method_reference', () {
      final ast = parseJava(
        'class C { void f(int... xs) { java.util.Arrays.stream(xs).forEach(System.out::println); } }',
        '21',
      );
      // Real construct, no crash / parse error is the load-bearing
      // assertion here.
      expect(findNodes(ast, 'method_declaration'), isNotEmpty);
    });

    test(
        'class_body_field_with_nested_generic_survives_method_vs_field_backtracking',
        () {
      final ast =
          parseJava('class C { Map<String, List<Integer>> field0; }', '21');
      expect(findNodes(ast, 'type_arguments').length, 2);
      expect(findNodes(ast, 'field_declaration'), isNotEmpty);
    });

    test('two_level_nested_generic_closes_from_a_merged_right_shift_token', () {
      final ast = parseJava(
        'class C { void f() { Map<String, List<Integer>> m; } }',
        '21',
      );
      // Two distinct `type_arguments` nodes: the outer `Map<...>` and
      // the inner `List<Integer>`.
      expect(findNodes(ast, 'type_arguments').length, 2);
    });

    test(
        'three_level_nested_generic_closes_from_a_merged_unsigned_right_shift_token',
        () {
      final ast = parseJava(
        'class C { void f() { Box<Box<Box<Integer>>> b; } }',
        '21',
      );
      expect(findNodes(ast, 'type_arguments').length, 3);
    });

    test(
        'real_right_shift_expression_still_parses_as_a_shift_after_the_splitting_fix',
        () {
      // `x >> 2` must still tokenize/parse as an actual shift operator,
      // not be mistaken for a stray generic closer — the split only
      // ever fires when the grammar specifically expects a bare
      // `GREATER_THAN`, which a shift-expression's own right-hand side
      // never does.
      final ast = parseJava('class C { void f() { int y = x >> 2; } }', '21');
      final tokens = collectTokens(ast);
      expect(
        tokens.any((t) => t.value == '>>'),
        isTrue,
        reason:
            'expected the real `>>` shift operator to survive as a single token',
      );
    });

    test('nested_generic_and_real_shift_expression_coexist_in_one_file', () {
      final ast = parseJava(
        'class C { void f() { int y = x >> 2; Map<String, List<Integer>> m; int z = x >>> 1; } }',
        '21',
      );
      expect(findNodes(ast, 'type_arguments').length, 2);
      final tokens = collectTokens(ast);
      final shiftTokens = [
        for (final t in tokens)
          if (t.value == '>>' || t.value == '>>>') t.value,
      ];
      expect(shiftTokens, ['>>', '>>>']);
    });

    test('many_scattered_nested_generics_in_one_large_file_all_parse_correctly',
        () {
      final buf = StringBuffer();
      for (var i = 0; i < 300; i++) {
        buf.writeln('Map<String, List<Integer>> field$i;');
      }
      final src = 'class C { $buf }';
      final ast = parseJava(src, '21');
      expect(findNodes(ast, 'type_arguments').length, 600);
    });
  });
}
