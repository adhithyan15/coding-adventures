/// Edge tests for `coding_adventures_suffix_tree`:
/// empty inputs, overlaps, ties, astral scalars, lone
/// surrogates, and value equality.
library;

import 'package:coding_adventures_suffix_tree/suffix_tree.dart';
import 'package:test/test.dart';

void main() {
  group('edges', () {
    test('empty text and pattern behave exactly', () {
      final empty = SuffixTree.build('');
      expect(empty.nodeCount(), 1);
      expect(empty.search(''), [0]);
      expect(empty.search('a'), isEmpty);
      expect(empty.countOccurrences(''), 1);
      expect(empty.longestRepeatedSubstring(), '');
      expect(empty.allSuffixes(), isEmpty);

      final tree = SuffixTree.build('abc');
      // Empty patterns match at every position plus the end.
      expect(tree.search(''), [0, 1, 2, 3]);
      expect(tree.countOccurrences(''), 4);
      expect(tree.search('abcd'), isEmpty);
      expect(longestCommonSubstring('', 'abc'), '');
      expect(longestCommonSubstring('abc', ''), '');
    });

    test('overlapping matches all report', () {
      final tree = SuffixTree.build('aaaa');
      expect(tree.search('aa'), [0, 1, 2]);
      expect(tree.countOccurrences('aa'), 3);
      expect(tree.search('aaaa'), [0]);
      expect(tree.longestRepeatedSubstring(), 'aaa');
    });

    test('first maximal alignment wins ties', () {
      // 'ab' and 'cd' tie at length 2: row-major order keeps 'ab'.
      expect(longestCommonSubstring('xxabxxcd', 'abzzcd'), 'ab');
      // Repeated-substring ties keep the first pair.
      expect(SuffixTree.build('abcab').longestRepeatedSubstring(), 'ab');
      expect(SuffixTree.build('abcdef').longestRepeatedSubstring(), '');
    });

    test('astral scalars count as single chars', () {
      // U+1F600 GRINNING FACE: one scalar, two UTF-16 units.
      final tree = SuffixTree.build('a\u{1f600}b\u{1f600}');
      expect(tree.nodeCount(), 5);
      expect(tree.search('\u{1f600}'), [1, 3]);
      expect(tree.allSuffixes()[1], '\u{1f600}b\u{1f600}');
      expect(tree.longestRepeatedSubstring(), '\u{1f600}');
      expect(
          longestCommonSubstring('x\u{1f600}y', 'z\u{1f600}w'), '\u{1f600}');
    });

    test('lone surrogates throw at every entry point', () {
      const high = '\ud800';
      const low = '\udc00';
      // Build entry points.
      for (final bad in [
        high,
        low,
        'a${high}b',
        'a${low}b',
        '${high}A',
        'A$high',
      ]) {
        expect(() => SuffixTree.build(bad), throwsA(isA<ArgumentError>()));
        expect(
          () => SuffixTree.buildUkkonen(bad),
          throwsA(isA<ArgumentError>()),
        );
      }
      // Search patterns.
      final tree = SuffixTree.build('abc');
      for (final bad in [high, low, 'a$high']) {
        expect(() => tree.search(bad), throwsA(isA<ArgumentError>()));
        expect(
          () => tree.countOccurrences(bad),
          throwsA(isA<ArgumentError>()),
        );
      }
      // Common-substring inputs.
      for (final bad in [high, low]) {
        expect(
          () => longestCommonSubstring(bad, 'abc'),
          throwsA(isA<ArgumentError>()),
        );
        expect(
          () => longestCommonSubstring('abc', bad),
          throwsA(isA<ArgumentError>()),
        );
      }
      // A valid pair straddling the boundary still decodes.
      expect(SuffixTree.build('\u{1f600}').nodeCount(), 2);
    });

    test('ukkonen entry builds identical trees', () {
      final a = SuffixTree.build('banana');
      final b = SuffixTree.buildUkkonen('banana');
      expect(a, b);
      expect(a.hashCode, b.hashCode);
    });

    test('trees compare by text and structure', () {
      final a = SuffixTree.build('banana');
      expect(a, SuffixTree.build('banana'));
      expect(a.hashCode, SuffixTree.build('banana').hashCode);
      expect(a == SuffixTree.build('banano'), isFalse);
      expect(a == 'not a tree', isFalse);
    });

    test('nodes compare index and children deeply', () {
      final a = SuffixTreeNode(suffixIndex: 3);
      final b = SuffixTreeNode(suffixIndex: 3);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == SuffixTreeNode(suffixIndex: 4), isFalse);
      expect(a == SuffixTreeNode(), isFalse);
      expect(SuffixTreeNode() == SuffixTreeNode(), isTrue);
      expect(a == 'not a node', isFalse);
      a.children.add(SuffixTreeNode(suffixIndex: 0));
      expect(a == b, isFalse);
      b.children.add(SuffixTreeNode(suffixIndex: 1));
      expect(a == b, isFalse);
      b.children[0].suffixIndex = 0;
      expect(a, b);
    });

    test('single chars and full matches', () {
      final tree = SuffixTree.build('x');
      expect(tree.search('x'), [0]);
      expect(tree.longestRepeatedSubstring(), '');
      expect(tree.allSuffixes(), ['x']);
      expect(tree.nodeCount(), 2);
      expect(longestCommonSubstring('abc', 'abc'), 'abc');
      expect(longestCommonSubstring('abc', 'def'), '');
    });
  });
}
