/// Unit tests for the scanner, mirroring the reference suite (7 tests).
library;

import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

void main() {
  group('scanner', () {
    test('basic', () {
      final s = Scanner('hello');
      expect(s.done(), isFalse);
      expect(s.advance(), equals(0x68));
      expect(s.advance(), equals(0x65));
      expect(s.pos, equals(2));
    });

    test('match str', () {
      final s = Scanner('hello world');
      expect(s.matchStr('hello'), isTrue);
      expect(s.matchStr('xyz'), isFalse);
      expect(s.matchStr(' world'), isTrue);
    });

    test('consume while', () {
      final s = Scanner('   abc');
      final spaces = s.consumeWhile((c) => c == 0x20);
      expect(spaces, equals('   '));
      expect(s.pos, equals(3));
    });

    test('is ascii punctuation', () {
      expect(isAsciiPunctuation(0x21), isTrue);
      expect(isAsciiPunctuation(0x2A), isTrue);
      expect(isAsciiPunctuation(0x5F), isTrue);
      expect(isAsciiPunctuation(0x61), isFalse);
      expect(isAsciiPunctuation(0x31), isFalse);
    });

    test('is unicode whitespace', () {
      expect(isUnicodeWhitespace(0x20), isTrue);
      expect(isUnicodeWhitespace(0x09), isTrue);
      expect(isUnicodeWhitespace(0x0A), isTrue);
      expect(isUnicodeWhitespace(0x00A0), isTrue);
      expect(isUnicodeWhitespace(0x61), isFalse);
    });

    test('normalize link label', () {
      expect(normalizeLinkLabel('Example'), equals('example'));
      expect(normalizeLinkLabel('  EXAMPLE  '), equals('example'));
      expect(normalizeLinkLabel('foo  bar'), equals('foo bar'));
    });

    test('normalize url', () {
      expect(normalizeUrl('hello world'), equals('hello%20world'));
      expect(
          normalizeUrl('https://example.com'), equals('https://example.com'));
    });
  });
}
