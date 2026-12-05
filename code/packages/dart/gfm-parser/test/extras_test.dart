/// Regression extras: termination guarantees and the mirrored-panic
/// class. The blockquote hang shape loops the reference forever; this
/// lane terminates (see the ASCII-gating proof in `block_parser.dart`).
library;

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

void main() {
  group('termination', () {
    test('non-ascii whitespace before quote marker stays a paragraph', () {
      // The reference hangs here (Unicode-trim detection vs ASCII strip);
      // CommonMark only allows spaces, so this is paragraph text.
      final doc = parse('\u{2028}> x\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! ParagraphNode) fail('got $first');
      expect(first.children.length, equals(1));
    });

    test('hostile hang shape terminates with sensible blocks', () {
      final src = '\u{2028}>a?>]\t\n~~~~';
      final doc = parse(src);
      expect(doc.children.length, equals(2));
      expect(doc.children[0], isA<ParagraphNode>());
      expect(doc.children[1], isA<CodeBlockNode>());
    });

    test('ascii blockquotes still nest', () {
      final doc = parse('> > nested\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! BlockquoteNode) fail('got $first');
      expect(first.children.length, equals(1));
      expect(first.children[0], isA<BlockquoteNode>());
    });
  });

  group('mirrored panics', () {
    test('mid-sequence slicing throws StateError', () {
      // The reference aborts at these points; the lane throws instead
      // (differential treats both as refusal).
      expect(() => parse('[a](b\\\u00e9)'), throwsA(isA<StateError>()));
      expect(() => parse('a <!-- \u00e9 --> b'), throwsA(isA<StateError>()));
      expect(() => parse('a <? \u00e9 ?> b'), throwsA(isA<StateError>()));
      expect(() => parse('a <![CDATA[\u00e9]]> b'), throwsA(isA<StateError>()));
    });
  });
}
