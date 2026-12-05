/// Unit tests for entities, mirroring the reference suite (9 tests).
library;

import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

void main() {
  group('entities', () {
    test('named entity amp', () {
      expect(decodeEntity('&amp;'), equals('&'));
    });

    test('named entity lt gt', () {
      expect(decodeEntity('&lt;'), equals('<'));
      expect(decodeEntity('&gt;'), equals('>'));
    });

    test('named entity quot', () {
      expect(decodeEntity('&quot;'), equals('"'));
    });

    test('decimal entity', () {
      expect(decodeEntity('&#65;'), equals('A'));
      expect(decodeEntity('&#169;'), equals('©'));
    });

    test('hex entity', () {
      expect(decodeEntity('&#x41;'), equals('A'));
      expect(decodeEntity('&#X41;'), equals('A'));
      expect(decodeEntity('&#xA9;'), equals('©'));
    });

    test('null entity becomes replacement char', () {
      expect(decodeEntity('&#0;'), equals('\u{FFFD}'));
    });

    test('unknown entity unchanged', () {
      expect(decodeEntity('&notvalid;'), equals('&notvalid;'));
    });

    test('decode entities string', () {
      expect(decodeEntities('Tom &amp; Jerry'), equals('Tom & Jerry'));
      expect(decodeEntities('&lt;p&gt;'), equals('<p>'));
      expect(decodeEntities('no entities'), equals('no entities'));
    });

    test('lookup named entity', () {
      expect(lookupNamedEntity('amp'), equals('&'));
      expect(lookupNamedEntity('copy'), equals('©'));
      expect(lookupNamedEntity('notexist'), isNull);
    });
  });
}
