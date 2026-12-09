/// Mirror tests for `coding_adventures_suffix_tree`:
/// every reference test transcribed.
library;

import 'package:coding_adventures_suffix_tree/suffix_tree.dart';
import 'package:test/test.dart';

void main() {
  group('mirrors', () {
    test('search and count work', () {
      final tree = SuffixTree.build('banana');
      expect(tree.search('ana'), [1, 3]);
      expect(tree.countOccurrences('ana'), 2);
      expect(tree.nodeCount(), 7);
    });

    test('substring helpers work', () {
      final tree = SuffixTree.build('banana');
      expect(tree.longestRepeatedSubstring(), 'ana');
      expect(longestCommonSubstring('xabxac', 'abcabxabcd'), 'abxa');
      expect(tree.allSuffixes()[0], 'banana');
    });
  });
}
