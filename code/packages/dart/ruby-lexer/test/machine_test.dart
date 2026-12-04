/// Mirrors of the reference `machine.rs` unit tests.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

void main() {
  group('machine', () {
    test('ruby 1.8 parses cleanly', () {
      final definition = definitionForVersion('1.8');
      expect(definition.name, equals('ruby-1.8-lexer'));
      expect(definition.profile, equals('lexer/v1'));
      expect(definition.states.any((s) => s.id == 'data'), isTrue);
      expect(definition.states.any((s) => s.id == 'done'), isTrue);
    });

    test('ruby default version is 1.8', () {
      final definition = definitionForVersion('');
      expect(definition.name, equals('ruby-1.8-lexer'));
    });

    test('unknown version errors', () {
      try {
        definitionForVersion('0.9');
        fail('expected a version error');
      } on String catch (e) {
        expect(e, contains('not a recognized Ruby era'));
        expect(e, contains('ruby-version-evolution.md'));
      }
    });

    test('all 15 era versions are accepted', () {
      for (final v in eraVersions) {
        final definition = definitionForVersion(v);
        expect(definition.name, equals('ruby-$v-lexer'),
            reason:
                'version $v produced unexpected machine name ${definition.name}');
        expect(definition.states.any((s) => s.id == 'data'), isTrue);
        expect(definition.states.any((s) => s.id == 'done'), isTrue);
      }
    });

    test('era versions list is chronological and unique', () {
      final seen = <String>{};
      for (final v in eraVersions) {
        expect(seen.add(v), isTrue, reason: 'duplicate era version $v');
      }
      expect(eraVersions, contains('1.8'));
      expect(eraVersions.last, equals('3.3'));
    });
  });
}
