/// Mirror of the reference crate's test module.
library;

import 'package:coding_adventures_haskell_lexer/haskell_lexer.dart';
import 'package:test/test.dart';

void main() {
  group('reference', () {
    test('tokenizes_layout_sensitive_snippet', () {
      final tokens = tokenizeHaskell('let\n  x = y\nin x', '2010');
      expect(tokens[0].type, 'KEYWORD');
      expect(tokens[0].value, 'let');
    });

    test('all_supported_versions_load', () {
      for (final version in supportedHaskellVersions) {
        final tokens = tokenizeHaskell('x', version);
        expect(tokens[0].type, 'NAME', reason: 'version $version');
      }
    });

    test('unknown_version_returns_error', () {
      expect(
        () => tokenizeHaskell('int x = 1;', '99'),
        throwsA(
          isA<ArgumentError>().having(
            (e) => e.message,
            'message',
            contains('99'),
          ),
        ),
      );
    });
  });
}
