/// Port of the reference `segment-tree` suite (2 tests).
library;

import 'package:coding_adventures_segment_tree/segment_tree.dart';
import 'package:test/test.dart';

void main() {
  test('sum tree queries and updates', () {
    final tree = SegmentTree.sumInts([2, 1, 5, 3, 4]);
    expect(tree.query(1, 3), equals(9));
    tree.update(2, 7);
    expect(tree.query(1, 3), equals(11));
    expect(tree.toArray(), equals([2, 1, 7, 3, 4]));
  });

  test('min and max trees work', () {
    final values = [2, 1, 5, 3, 4];
    final minTree = SegmentTree.minInts(values);
    final maxTree = SegmentTree.maxInts(values);
    expect(minTree.query(1, 4), equals(1));
    expect(maxTree.query(1, 4), equals(5));
  });
}
