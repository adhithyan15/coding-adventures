/// Coverage round 2: targeted behavioral tests for the remaining arms.
/// Every expectation was verified against the reference first.
library;

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

String textsOf(DocumentNode doc) {
  final out = <String>[];
  void walk(Node node) {
    if (node is TextNode) {
      out.add(node.value);
    } else if (node is ParagraphNode) {
      for (final c in node.children) {
        walk(c);
      }
    } else if (node is EmphasisNode) {
      for (final c in node.children) {
        walk(c);
      }
    } else if (node is StrongNode) {
      for (final c in node.children) {
        walk(c);
      }
    } else if (node is StrikethroughNode) {
      for (final c in node.children) {
        walk(c);
      }
    } else if (node is LinkNode) {
      for (final c in node.children) {
        walk(c);
      }
    }
  }

  for (final c in doc.children) {
    walk(c);
  }
  return out.join('|');
}

void main() {
  group('html detection edges', () {
    test('close tag shapes', () {
      expect(textsOf(parse('</>\n')), equals('</>'));
      final invalid = parse('</1>\n');
      expect(invalid.children[0], isA<ParagraphNode>());
      expect(parse('</a>\n').children[0], isA<RawBlockNode>());
    });

    test('unterminated attribute stays literal', () {
      final doc = parse('<a b="c"   \n');
      expect(doc.children.length, equals(1));
      expect(doc.children[0], isA<ParagraphNode>());
    });

    test('type-7 attribute shapes', () {
      expect(parse('<a b="c" >\n').children[0], isA<RawBlockNode>());
      expect(parse("<a b='c'>\n").children[0], isA<RawBlockNode>());
      expect(parse("<a b='c>\n").children[0], isA<ParagraphNode>());
      expect(parse('<a b=c>\n').children[0], isA<RawBlockNode>());
      expect(parse('<a b=c d=e>\n').children[0], isA<RawBlockNode>());
      expect(parse('<a b=c`d>\n').children[0], isA<ParagraphNode>());
      expect(parse('<a b=c<d>\n').children[0], isA<ParagraphNode>());
      expect(parse('<a b=>\n').children[0], isA<ParagraphNode>());
      expect(parse('<a b=\n').children[0], isA<ParagraphNode>());
    });
  });

  group('list marker edges', () {
    test('markers', () {
      expect(parseListMarker('   '), isNull);
      expect(parseListMarker('    - x'), isNull);
      final tab = parseListMarker('-\tx')!;
      expect(tab.ordered, isFalse);
      expect(parse('-\tx\n').children[0], isA<ListNode>());
      final orderedTab = parseListMarker('1.\tx')!;
      expect(orderedTab.ordered, isTrue);
      expect(parse('1.\tx\n').children[0], isA<ListNode>());
    });

    test('list reuse and split', () {
      final merged = parse('- - a\n- b\n');
      expect(merged.children.length, equals(1));
      final outer = merged.children[0];
      if (outer is! ListNode) fail('got $outer');
      expect(outer.children.length, equals(2));
      final split = parse('- a\n1. b\n');
      expect(split.children.length, equals(2));
      expect(split.children[0], isA<ListNode>());
      expect(split.children[1], isA<ListNode>());
    });

    test('list rejoins after blank inside quote', () {
      final doc = parse('> - a\n> \n> - b\n');
      expect(doc.children.length, equals(1));
      final quote = doc.children[0];
      if (quote is! BlockquoteNode) fail('got $quote');
      expect(quote.children.length, equals(1));
      final list = quote.children[0];
      if (list is! ListNode) fail('got $list');
      expect(list.tight, isFalse);
      expect(list.children.length, equals(2));
    });

    test('thematic break ejects list item', () {
      final doc = parse('- a\n---\n');
      expect(doc.children.length, equals(2));
      expect(doc.children[0], isA<ListNode>());
      expect(doc.children[1], isA<ThematicBreakNode>());
    });

    test('list rejoins after invisible paragraph', () {
      // The link-def paragraph is removed by the blank line, so the next
      // item reuses the existing list node.
      final doc = parse('- a\n\n[x]: /u\n\n- b\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! ListNode) fail('got $first');
      expect(first.children.length, equals(2));
    });
  });

  group('link definition edges', () {
    test('malformed definitions stay literal', () {
      for (final src in [
        '[a\\\n',
        '[a]: <bc',
        '[a]: <b\nc>\n',
        '[a]: <b<c>\n',
        '[a]: b)\n',
        '[a]: )\n',
        '[a]: b (t\nx)\n',
      ]) {
        final doc = parse(src);
        expect(doc.children.length, equals(1), reason: src);
        expect(doc.children[0], isA<ParagraphNode>(), reason: src);
      }
    });

    test('angle backslash and nested parens', () {
      final angled = parse('[a]: <b\\c>\n\n[a]\n');
      final first = angled.children[0];
      if (first is! ParagraphNode) fail('got $first');
      final link = first.children[0];
      if (link is! LinkNode) fail('got $link');
      expect(link.destination, equals('b%5Cc'));
      final nested = parse('[a]: b(c)\n\n[a]\n');
      final first2 = nested.children[0];
      if (first2 is! ParagraphNode) fail('got $first2');
      final link2 = first2.children[0];
      if (link2 is! LinkNode) fail('got $link2');
      expect(link2.destination, equals('b(c)'));
    });
  });

  group('blockquote edges', () {
    test('reuse and fresh quotes', () {
      final reused = parse('> a\n> b\n');
      expect(reused.children.length, equals(1));
      expect(reused.children[0], isA<BlockquoteNode>());
      final fresh = parse('x\n> a\n');
      expect(fresh.children.length, equals(2));
      expect(fresh.children[1], isA<BlockquoteNode>());
    });

    test('quote reopens into sibling after invisible line', () {
      // The link-def-only line closes the quote while adding nothing, so
      // the next quote reuses the existing node.
      final doc = parse('> ```\n> x\n> ```\n[a]: /u\n> b\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! BlockquoteNode) fail('got $first');
      expect(first.children.length, equals(2));
      expect(first.children[0], isA<CodeBlockNode>());
      expect(first.children[1], isA<ParagraphNode>());
    });

    test('tab after marker', () {
      final doc = parse('>\tx\n');
      expect(doc.children.length, equals(1));
      expect(doc.children[0], isA<BlockquoteNode>());
      final blank = parse('>\t  \npara\n');
      expect(blank.children.length, equals(2));
      final first = blank.children[0];
      if (first is! BlockquoteNode) fail('got $first');
      expect(first.children, isEmpty);
    });

    test('narrow tab after indented marker', () {
      final doc = parse('  >\tx\n');
      expect(doc.children.length, equals(1));
      expect(doc.children[0], isA<BlockquoteNode>());
    });

    test('narrow tab in quote continuation', () {
      final doc = parse('> a\n  >\tb\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! BlockquoteNode) fail('got $first');
      expect(first.children.length, equals(1));
    });
  });

  group('inline edges', () {
    test('comment dash invalidates', () {
      expect(textsOf(parse('a <!-- ---> b')), equals('a <!-- ---> b'));
    });

    test('closing tags', () {
      expect(textsOf(parse('a </> b')), equals('a </> b'));
      final doc = parse('a </a> b');
      final first = doc.children[0];
      if (first is! ParagraphNode) fail('got $first');
      expect(first.children.whereType<RawInlineNode>().length, equals(1));
    });

    test('newlines in tags invalidate', () {
      final doc = parse('a <a\n\n> b');
      expect(doc.children.length, equals(2));
      expect(
          textsOf(parse('a <a b="c\nd\ne"> b')), equals('a <a b="c|d|e"> b'));
    });

    test('empty unquoted attr invalidates', () {
      expect(textsOf(parse('a <a b=> b')), equals('a <a b=> b'));
    });

    test('double newline in tag fails directly', () {
      // Reachable only via direct parseInline (blocks split newlines).
      final nodes = parseInline('a <a\n\n> b', {});
      expect(nodes.any((n) => n is RawInlineNode), isFalse);
    });

    test('email domain edges stay literal', () {
      for (final src in [
        '<a@b..c>',
        '<a@b_c.com>',
        '<a@-b.com>',
        '<a@b-.com>',
      ]) {
        final doc = parse(src);
        final first = doc.children[0];
        if (first is! ParagraphNode) fail('$src: got $first');
        expect(first.children.whereType<AutolinkNode>(), isEmpty, reason: src);
      }
    });

    test('unterminated title stays literal', () {
      expect(textsOf(parse('[a](b "t)')), equals('[|a|](b "t)'));
    });

    test('angle destination backslash', () {
      final doc = parse('[a](<b\\x>)');
      final first = doc.children[0];
      if (first is! ParagraphNode) fail('got $first');
      final link = first.children[0];
      if (link is! LinkNode) fail('got $link');
      expect(link.destination, equals('b%5Cx'));
    });

    test('strong and strike alts', () {
      String altOf(String src) {
        final doc = parse(src);
        final first = doc.children[0];
        if (first is! ParagraphNode) fail('got $first');
        final img = first.children[0];
        if (img is! ImageNode) fail('got $img');
        return img.alt;
      }

      expect(altOf('![**e**](c)'), equals('e'));
      expect(altOf('![~~e~~](c)'), equals('e'));
    });

    test('escaped-only row rejects table', () {
      final doc = parse('| h |\n|---|\na\\|b\n');
      expect(doc.children.length, equals(1));
      expect(doc.children[0], isA<ParagraphNode>());
    });

    test('blank body row rejects table', () {
      final doc = parse('| a |\n|---|\n \n');
      expect(doc.children.length, equals(1));
      expect(doc.children[0], isA<ParagraphNode>());
    });

    test('short entities stay literal', () {
      expect(textsOf(parse('a&')), equals('a&'));
      expect(textsOf(parse('a&#')), equals('a&#'));
      expect(textsOf(parse('a&#x')), equals('a&#x'));
    });
  });

  group('link definition edges', () {
    test('truncated definitions stay literal', () {
      for (final src in [
        '[a\\\n',
        '[a]: <bc',
        '[a]: <b\nc>\n',
        '[a]: <b<c>\n',
        '[a]: b)\n',
        '[a]: )\n',
        '[a]: b (t\nx)\n',
      ]) {
        final doc = parse(src);
        expect(doc.children.length, equals(1), reason: src);
        expect(doc.children[0], isA<ParagraphNode>(), reason: src);
      }
    });

    test('nbsp-only line is not a setext underline', () {
      final doc = parse('x\n \u00a0\n');
      expect(doc.children.length, equals(1));
      expect(doc.children[0], isA<ParagraphNode>());
    });
  });

  group('decode edges', () {
    test('decodeEntity rejects', () {
      expect(decodeEntity('xx'), equals('xx'));
      expect(decodeEntity('&ab'), equals('&ab'));
      expect(decodeEntity('&#x;'), equals('&#x;'));
      expect(decodeEntity('&#-1;'), equals('&#-1;'));
      expect(decodeEntity('&#99999999999999999999999;'),
          equals('&#99999999999999999999999;'));
      expect(decodeEntity('&#4294967296;'), equals('&#4294967296;'));
      expect(decodeEntity('&#xD800;'), equals('\u{FFFD}'));
      expect(decodeEntity('&#x110000;'), equals('\u{FFFD}'));
      expect(decodeEntity('&#4294967295;'), equals('\u{FFFD}'));
    });
  });

  group('scanner edges', () {
    test('astral advance and peek', () {
      final s = Scanner('😀ab');
      expect(s.advance(), equals(0x1F600));
      expect(s.pos, equals(4));
      expect(s.peek(5), equals(''));
      final t = Scanner('ab');
      expect(t.peek(5), equals(''));
      t.skip(99);
      expect(t.advance(), equals(0));
    });

    test('zero classifications', () {
      expect(isUnicodePunctuation(0), isFalse);
      expect(isUnicodeWhitespace(0), isFalse);
    });

    test('skip indent stops at content', () {
      final s = Scanner('  x');
      s.skipIndent(5);
      expect(s.pos, equals(2));
    });
  });
}
