/// Mirror of the reference crate's test module.
library;

import 'package:coding_adventures_haskell_parser/haskell_parser.dart';
import 'package:test/test.dart';

String nestedParenSource(int n) => '${'(' * n}1${')' * n}';

void main() {
  group('reference', () {
    test('parses_basic_name', () {
      final ast = parseHaskell('x', '2010');
      expect(ast.ruleName, 'file');
    });

    test('all_supported_versions_load', () {
      for (final version in supportedHaskellParserVersions) {
        final ast = parseHaskell('x', version);
        expect(ast.ruleName, 'file', reason: 'version $version');
      }
    });

    test('unknown_version_returns_error', () {
      expect(
        () => parseHaskell('x', '99'),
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
      expect(() => parseHaskell(nestedParenSource(5000), '2010'),
          throwsA(anything),
          reason:
              'deeply-nested input must fail with an error, not parse or crash');
    });

    test('reasonable_nesting_stays_under_the_cap', () {
      expect(
          () => parseHaskell(nestedParenSource(10), '2010'), returnsNormally);
    });
  });
}
