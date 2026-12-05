/// Unit tests for the inline parser, mirroring the reference suite
/// (8 tests).
library;

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

List<InlineNode> parse(String s) => parseInline(s, {});

void main() {
  group('inline parser', () {
    test('plain text', () {
      final nodes = parse('hello');
      expect(nodes.length, equals(1));
      final first = nodes[0];
      if (first is! TextNode) fail('got $first');
      expect(first.value, equals('hello'));
    });

    test('emphasis', () {
      final nodes = parse('*hello*');
      expect(nodes.length, equals(1));
      expect(nodes[0], isA<EmphasisNode>());
    });

    test('strong', () {
      final nodes = parse('**bold**');
      expect(nodes.length, equals(1));
      expect(nodes[0], isA<StrongNode>());
    });

    test('code span', () {
      final nodes = parse('`code`');
      expect(nodes.length, equals(1));
      final first = nodes[0];
      if (first is! CodeSpanNode) fail('got $first');
      expect(first.value, equals('code'));
    });

    test('soft break', () {
      final nodes = parse('hello\nworld');
      expect(nodes.any((n) => n is SoftBreakNode), isTrue);
    });

    test('hard break', () {
      final nodes = parse('hello  \nworld');
      expect(nodes.any((n) => n is HardBreakNode), isTrue);
    });

    test('backslash escape', () {
      final nodes = parse('\\*literal');
      final first = nodes[0];
      if (first is! TextNode) fail('got $first');
      expect(first.value.startsWith('*'), isTrue);
    });

    test('entity decode', () {
      final nodes = parse('&amp;');
      final first = nodes[0];
      if (first is! TextNode) fail('got $first');
      expect(first.value, equals('&'));
    });
  });
}
