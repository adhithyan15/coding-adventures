/// Port of the reference `rust/xml-parser` builder module tests
/// (all 8 tests): quote stripping and XML-declaration
/// pseudo-attribute scanning — plus white-box tests pinning every
/// fail-closed builder arm with hand-built CSTs (unreachable through
/// the fixed grammar unless grammar and builder drift apart). The
/// builder is public-in-src (barrel-hidden), mirroring the
/// reference's private module.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_xml_parser/src/builder.dart';
import 'package:coding_adventures_xml_parser/xml_parser.dart';
import 'package:test/test.dart';

Token tok(String type, String value) =>
    Token(type: type, value: value, line: 1, column: 1);

ASTNode node(String rule, List<Object> children) =>
    ASTNode(ruleName: rule, children: children);

void main() {
  group('builder internals', () {
    test('strip quotes double', () {
      expect(stripQuotes('"hi"'), equals('hi'));
    });

    test('strip quotes single', () {
      expect(stripQuotes("'hi'"), equals('hi'));
    });

    test('strip quotes degenerate passthrough', () {
      // Too short, or mismatched quotes — returned unchanged.
      expect(stripQuotes(''), equals(''));
      expect(stripQuotes('x'), equals('x'));
      expect(stripQuotes('"mismatch\''), equals('"mismatch\''));
    });

    test('xml declaration both pseudo attrs', () {
      final (v, e) = parseXmlDeclaration(' version="1.0" encoding="UTF-8"');
      expect(v, equals('1.0'));
      expect(e, equals('UTF-8'));
    });

    test('xml declaration single quotes', () {
      final (v, e) = parseXmlDeclaration("version='1.1' encoding='us-ascii'");
      expect(v, equals('1.1'));
      expect(e, equals('us-ascii'));
    });

    test('xml declaration missing attr is none', () {
      final (v, e) = parseXmlDeclaration('version="1.0"');
      expect(v, equals('1.0'));
      expect(e, isNull);
    });

    test('pseudo attr rejects unquoted value', () {
      // A value not wrapped in quotes yields None.
      expect(pseudoAttr('version=1.0', 'version'), isNull);
    });

    test('pseudo attr absent returns none', () {
      expect(pseudoAttr('encoding="UTF-8"', 'version'), isNull);
    });
  });

  group('fail-closed builder arms', () {
    test('element rejects token-only and unknown-kind inners', () {
      final ns = NamespaceStack();
      expect(
          () => buildElement(node('element', [tok('EOF', '')]), ns),
          throwsA(isA<XmlParseError>().having((e) => e.message, 'message',
              contains('malformed element node'))));
      expect(
          () => buildElement(node('element', [node('bogus', [])]), ns),
          throwsA(isA<XmlParseError>()
              .having((e) => e.message, 'message', contains('bogus'))));
    });

    test('container rejects truncated tag sequences', () {
      final ns = NamespaceStack();
      // No TAG_CLOSE at all.
      expect(
          () => buildContainer(
              node('container_element', [
                tok('OPEN_TAG_START', '<'),
                tok('TAG_NAME', 'a'),
              ]),
              ns),
          throwsA(isA<XmlParseError>().having(
              (e) => e.message, 'message', contains("start tag missing '>'"))));
      // No CLOSE_TAG_START.
      expect(
          () => buildContainer(
              node('container_element', [
                tok('OPEN_TAG_START', '<'),
                tok('TAG_NAME', 'a'),
                tok('TAG_CLOSE', '>'),
              ]),
              ns),
          throwsA(isA<XmlParseError>().having(
              (e) => e.message, 'message', contains('missing closing tag'))));
      // CLOSE_TAG_START with no TAG_NAME after it.
      expect(
          () => buildContainer(
              node('container_element', [
                tok('OPEN_TAG_START', '<'),
                tok('TAG_NAME', 'a'),
                tok('TAG_CLOSE', '>'),
                tok('CLOSE_TAG_START', '</'),
                tok('TAG_CLOSE', '>'),
              ]),
              ns),
          throwsA(isA<XmlParseError>().having((e) => e.message, 'message',
              contains('closing tag missing name'))));
      // End tag named but start tag nameless.
      expect(
          () => buildContainer(
              node('container_element', [
                tok('OPEN_TAG_START', '<'),
                tok('TAG_CLOSE', '>'),
                tok('CLOSE_TAG_START', '</'),
                tok('TAG_NAME', 'a'),
                tok('TAG_CLOSE', '>'),
              ]),
              ns),
          throwsA(isA<XmlParseError>().having((e) => e.message, 'message',
              contains('start tag missing name'))));
    });

    test('start tag rejects nameless elements', () {
      final ns = NamespaceStack();
      expect(
          () => buildStartTag(
              node('empty_element', [
                tok('OPEN_TAG_START', '<'),
                tok('SELF_CLOSE', '/>'),
              ]),
              const [],
              ns),
          throwsA(isA<XmlParseError>().having(
              (e) => e.message, 'message', contains('element has no name'))));
    });

    test('attribute rejects missing name or value', () {
      expect(
          () => readAttribute(node('attribute', [tok('TAG_NAME', 'a')])),
          throwsA(isA<XmlParseError>().having(
              (e) => e.message, 'message', contains('malformed attribute'))));
      expect(
          () => readAttribute(node('attribute', [tok('ATTR_VALUE', '"v"')])),
          throwsA(isA<XmlParseError>().having(
              (e) => e.message, 'message', contains('malformed attribute'))));
    });
  });
}
