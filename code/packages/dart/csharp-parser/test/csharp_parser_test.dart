/// Mirror of the reference crate's test module.
library;

import 'package:coding_adventures_csharp_parser/csharp_parser.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:test/test.dart';

String nestedParenSource(int n) =>
    'class C { void M() { var x = ${'(' * n}1${')' * n}; } }';

void main() {
  group('reference', () {
    test('parses_basic_class', () {
      final ast = parseCSharp('class Hello {}', '12.0');
      expect(ast.ruleName, 'compilation_unit');
    });

    test('all_supported_versions_load', () {
      for (final version in supportedCSharpParserVersions) {
        final ast = parseCSharp('public class Foo {}', version);
        expect(ast.ruleName, 'compilation_unit', reason: 'version $version');
      }
    });

    test('unknown_version_returns_error', () {
      expect(
        () => parseCSharp('class Hello {}', '99.0'),
        throwsA(
          isA<ArgumentError>().having(
            (e) => e.message,
            'message',
            contains('99.0'),
          ),
        ),
      );
    });

    test('deeply_nested_input_fails_without_stack_overflow', () {
      // No threads in Dart; the entry-checked guard bounds recursion,
      // so this runs safely in-process.
      expect(
          () => parseCSharp(nestedParenSource(5000), '12.0'), throwsA(anything),
          reason:
              'deeply-nested input must fail with an error, not parse or crash');
    });

    test('reasonable_nesting_stays_under_the_cap', () {
      // 8 levels is the measured headroom at MAX_RULE_DEPTH = 190 on
      // this engine too (10 trips), matching the reference.
      expect(() => parseCSharp(nestedParenSource(8), '12.0'), returnsNormally);
    });

    test('two_level_nested_generic_closes_from_a_merged_right_shift_token', () {
      final ast = parseCSharp(
        'class C { void M() { Dictionary<string, List<int>> m; } }',
        '12.0',
      );
      expect(findNodes(ast, 'type_argument_list').length, 2);
    });

    test(
        'three_level_nested_generic_closes_from_a_merged_unsigned_right_shift_token',
        () {
      final ast = parseCSharp(
        'class C { void M() { Box<Box<Box<int>>> b; } }',
        '12.0',
      );
      expect(findNodes(ast, 'type_argument_list').length, 3);
    });

    test(
        'real_right_shift_expression_still_parses_as_a_shift_after_the_splitting_fix',
        () {
      final ast =
          parseCSharp('class C { void M() { int y = x >> 2; } }', '12.0');
      final tokens = collectTokens(ast);
      expect(
        tokens.any((t) => t.value == '>>'),
        isTrue,
        reason:
            'expected the real `>>` shift operator to survive as a single token',
      );
    });
  });
}
