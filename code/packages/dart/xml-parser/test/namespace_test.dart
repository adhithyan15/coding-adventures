/// Port of the reference `rust/xml-parser` namespace module tests
/// (all 15 tests): reserved prefixes, default-namespace handling,
/// scoping, qualified-name splitting, and entity decoding.
library;

import 'package:coding_adventures_xml_parser/xml_parser.dart';
import 'package:test/test.dart';

void main() {
  group('namespace stack', () {
    test('reserved prefixes resolve', () {
      final ns = NamespaceStack();
      expect(ns.resolvePrefix('xml'), equals(xmlNamespace));
      expect(ns.resolvePrefix('xmlns'), equals(xmlnsNamespace));
    });

    test('empty prefix with no default is no namespace', () {
      final ns = NamespaceStack();
      expect(ns.resolvePrefix(''), isNull);
    });

    test('unbound prefix errors', () {
      final ns = NamespaceStack();
      expect(() => ns.resolvePrefix('nope'), throwsA(isA<XmlParseError>()));
    });

    test('empty uri binding undeclares default', () {
      // `xmlns=""` maps the default prefix to the empty string, which
      // resolvePrefix treats as "no namespace".
      final ns = NamespaceStack();
      ns.push({'': ''});
      expect(ns.resolvePrefix(''), isNull);
    });

    test('push and pop scope', () {
      final ns = NamespaceStack();
      ns.push({'p': 'uri'});
      expect(ns.resolvePrefix('p'), equals('uri'));
      ns.pop();
      // After popping, the binding is gone.
      expect(() => ns.resolvePrefix('p'), throwsA(isA<XmlParseError>()));
    });
  });

  group('split qname', () {
    test('plain', () {
      expect(splitQname('name'), equals(('', 'name')));
    });

    test('prefixed', () {
      expect(splitQname('w:p'), equals(('w', 'p')));
    });

    test('rejects malformed', () {
      expect(() => splitQname(':local'),
          throwsA(isA<XmlParseError>())); // empty prefix
      expect(() => splitQname('prefix:'),
          throwsA(isA<XmlParseError>())); // empty local
      expect(() => splitQname('a:b:c'),
          throwsA(isA<XmlParseError>())); // two colons
    });
  });

  group('decode entities', () {
    test('named entities', () {
      expect(decodeEntities('a&amp;b&lt;c&gt;d&apos;e&quot;f'),
          equals('a&b<c>d\'e"f'));
    });

    test('decimal and hex refs', () {
      expect(decodeEntities('&#65;&#x42;&#X43;'), equals('ABC'));
    });

    test('plain text untouched', () {
      expect(decodeEntities('no entities here'), equals('no entities here'));
    });

    test('rejects unterminated', () {
      try {
        decodeEntities('a &amp b');
        fail('must not decode');
      } on XmlParseError catch (e) {
        expect(e.message, contains('unterminated'));
      }
    });

    test('rejects unknown entity', () {
      try {
        decodeEntities('&bogus;');
        fail('must not decode');
      } on XmlParseError catch (e) {
        expect(e.message, contains('unknown'));
      }
    });

    test('rejects bad numeric ref', () {
      expect(() => decodeEntities('&#zz;'), throwsA(isA<XmlParseError>()));
      expect(() => decodeEntities('&#xZZ;'), throwsA(isA<XmlParseError>()));
    });

    test('rejects out of range code point', () {
      // 0xD800 is a surrogate — not a valid scalar value.
      expect(() => decodeEntities('&#xD800;'), throwsA(isA<XmlParseError>()));
      // Beyond the Unicode range.
      expect(() => decodeEntities('&#x110000;'), throwsA(isA<XmlParseError>()));
    });
  });
}
