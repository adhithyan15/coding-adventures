/// Doc test for `coding_adventures_treap`: the README example
/// builds the documented order.
library;

import 'package:coding_adventures_treap/treap.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme example', () {
      final treap = Treap<int>().insert(8, 0.8).insert(3, 0.7).insert(10, 0.6);
      expect(treap.toSortedArray(), [3, 8, 10]);
      expect(treap.kthSmallest(2), 8);
    });
  });
}
