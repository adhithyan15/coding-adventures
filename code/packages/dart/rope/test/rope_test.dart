/// Port of the reference `rope` suite (2 tests).
library;

import 'package:coding_adventures_rope/rope.dart';
import 'package:test/test.dart';

void main() {
  test('concat split and index work', () {
    final rope = concat(ropeFromString('hello'), ropeFromString(' world'));
    expect(length(rope), equals(11));
    expect(ropeIndex(rope, 1), equals('e'));
    final parts = split(rope, 5);
    expect(ropeToString(parts.$1), equals('hello'));
    expect(ropeToString(parts.$2), equals(' world'));
  });

  test('editing and rebalance work', () {
    var rope = insert(ropeFromString('ace'), 1, 'b');
    rope = insert(rope, 3, 'd');
    expect(ropeToString(rope), equals('abcde'));
    rope = delete(rope, 1, 2);
    expect(ropeToString(rope), equals('ade'));
    rope = rebalance(concat(ropeFromString('ab'), ropeFromString('cdef')));
    expect(isBalanced(rope), isTrue);
    expect(depth(rope), lessThanOrEqualTo(3));
    expect(substring(rope, 1, 4), equals('bcd'));
  });
}
