/// Coverage-closing behavioral tests: every expectation below was
/// verified against the reference implementation before asserting.
library;

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

void main() {
  group('scanner api', () {
    test('positional api', () {
      final s = Scanner.at('hello world', 6);
      expect(s.pos, equals(6));
      expect(s.remaining(), equals(5));
      expect(s.peekSlice(5), equals('world'));
      expect(s.byteAt(0), equals(0x77));
      expect(s.byteAt(99), equals(0));
      expect(s.startsWithByte(0x77), isTrue);
      expect(s.startsWithByte(0x68), isFalse);
    });

    test('consume line', () {
      final s = Scanner('ab\ncd');
      expect(s.consumeLine(), equals('ab'));
      expect(s.pos, equals(2));
    });

    test('count and skip indent', () {
      expect(Scanner('   x').countIndent(), equals(3));
      expect(Scanner('\tx').countIndent(), equals(4));
      final s = Scanner('   x');
      s.skipIndent(2);
      expect(s.pos, equals(2));
      final t = Scanner('\tx');
      t.skipIndent(4);
      expect(t.pos, equals(1));
      final u = Scanner('\tx');
      u.skipIndent(2);
      expect(u.pos, equals(0));
    });

    test('is digit', () {
      expect(isDigit(0x35), isTrue);
      expect(isDigit(0x61), isFalse);
    });

    test('split peek slice throws', () {
      // Mirrors the reference slicing panic on a mid-sequence split.
      expect(() => Scanner('é').peekSlice(1), throwsA(anything));
    });
  });

  group('entities edges', () {
    test('trailing ampersand passes through', () {
      expect(decodeEntities('a&'), equals('a&'));
    });
  });

  group('lowercase overrides', () {
    test('labels fold like rust, not dart', () {
      // U+0130 lowercases to two chars in Rust but one in Dart; the
      // override table fixes label matching (1.1M-scalar differential
      // verified zero mismatches).
      final doc = parse('[İ]: /u\n\n[İ]\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! ParagraphNode) fail('got $first');
      expect(first.children[0], isA<LinkNode>());
      // 'İ' (one char) matches 'i̇' (two chars) only through the
      // Rust two-char expansion; Dart alone would miss it.
      final doc2 = parse('[İ]: /u\n\n[i̇]\n');
      final first2 = doc2.children[0];
      if (first2 is! ParagraphNode) fail('got $first2');
      expect(first2.children[0], isA<LinkNode>());
    });
  });

  group('link reference values', () {
    test('compare and hash', () {
      const a = LinkReference(destination: '/u', title: 't');
      const b = LinkReference(destination: '/u', title: 't');
      const c = LinkReference(destination: '/u', title: null);
      const d = LinkReference(destination: '/v', title: 't');
      expect(a == b, isTrue);
      expect(a == c, isFalse);
      expect(a == d, isFalse);
      expect(a == '/u', isFalse);
      expect(a.hashCode, equals(b.hashCode));
      final set = <LinkReference>{};
      set.add(a);
      set.add(b);
      set.add(c);
      expect(set.length, equals(2));
    });
  });

  group('block behaviors', () {
    test('backslash in link label', () {
      final doc = parse('[a\\[b]: /u\n\n[y][a\\[b]\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! ParagraphNode) fail('got $first');
      expect(first.children.length, equals(1));
      final link = first.children[0];
      if (link is! LinkNode) fail('got $link');
      expect(link.destination, equals('/u'));
    });

    test('blockquote tab continuation', () {
      final doc = parse('> a\n>\tb\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! BlockquoteNode) fail('got $first');
      expect(first.children.length, equals(1));
    });

    test('fenced code aborts when container closes', () {
      final doc = parse('> ```\ncode\n');
      expect(doc.children.length, equals(2));
      expect(doc.children[0], isA<BlockquoteNode>());
      expect(doc.children[1], isA<ParagraphNode>());
    });

    test('html block aborts when container closes', () {
      final doc = parse('> <div>\nx\n');
      expect(doc.children.length, equals(2));
      expect(doc.children[0], isA<BlockquoteNode>());
    });

    test('empty quote marker opens empty quote', () {
      final doc = parse('>\npara\n');
      expect(doc.children.length, equals(2));
      final first = doc.children[0];
      if (first is! BlockquoteNode) fail('got $first');
      expect(first.children, isEmpty);
    });

    test('narrow tab after quote marker', () {
      final doc = parse('  >\tx\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! BlockquoteNode) fail('got $first');
      expect(first.children.length, equals(1));
    });

    test('blank-separated same-marker lists merge loose', () {
      final doc = parse('- a\n\n- b\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! ListNode) fail('got $first');
      expect(first.tight, isFalse);
      expect(first.children.length, equals(2));
    });
  });

  group('inline behaviors', () {
    test('inactive bracket emits literal', () {
      final doc = parse('[x [a](b) c](d)');
      final first = doc.children[0];
      if (first is! ParagraphNode) fail('got $first');
      expect(first.children.whereType<TextNode>().map((t) => t.value).join(),
          contains(']'));
      expect(first.children.whereType<LinkNode>().length, equals(1));
    });

    test('unclosed html shapes stay literal', () {
      for (final src in [
        'a <!-- x',
        'a <? x',
        'a <![CDATA[x',
        'a <!x>',
        'a <a',
        'a <a@',
      ]) {
        final doc = parse(src);
        expect(doc.children.length, equals(1), reason: src);
        expect(doc.children[0], isA<ParagraphNode>(), reason: src);
      }
    });

    test('backslash before non-punctuation survives', () {
      final doc = parse('[a](b\\x)');
      final first = doc.children[0];
      if (first is! ParagraphNode) fail('got $first');
      final link = first.children[0];
      if (link is! LinkNode) fail('got $link');
      expect(link.destination, equals('b%5Cx'));
      final doc2 = parse('[a](b "t\\x")');
      final first2 = doc2.children[0];
      if (first2 is! ParagraphNode) fail('got $first2');
      final link2 = first2.children[0];
      if (link2 is! LinkNode) fail('got $link2');
      expect(link2.title, equals('t\\x'));
    });

    test('crlf between destination and title', () {
      // Reachable only via direct parseInline (blocks normalize newlines).
      final nodes = parseInline('[a](\r\nb)', {});
      expect(nodes.length, equals(1));
      expect(nodes[0], isA<LinkNode>());
    });

    test('image alt extraction arms', () {
      String altOf(String src) {
        final doc = parse(src);
        final first = doc.children[0];
        if (first is! ParagraphNode) fail('got $first');
        final img = first.children[0];
        if (img is! ImageNode) fail('got $img');
        return img.alt;
      }

      expect(altOf('![a`b`](c)'), equals('ab'));
      expect(altOf('![a\nb](c)'), equals('a b'));
      expect(altOf('![a  \nb](c)'), equals('a\nb'));
      expect(altOf('![*e*](c)'), equals('e'));
      expect(altOf('![<a@b.c>](c)'), equals('a@b.c'));
    });

    test('table row edges', () {
      final lead = parse('  | a |\n  |---|\n  | b |\n');
      expect(lead.children[0], isA<TableNode>());
      final esc = parse('| a\\|b |\n| --- |\n| c |\n');
      final first = esc.children[0];
      if (first is! TableNode) fail('got $first');
      final header = first.children[0];
      expect(header.children.length, equals(1));
    });
  });
}
