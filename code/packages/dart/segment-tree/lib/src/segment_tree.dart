/// Generic segment tree: range queries and point updates over an
/// array through a caller-chosen associative [combine] operation.
library;

/// A segment tree over [T], combining ranges with [combine].
///
/// The tree stores `4 * n + 4` nodes in 1-indexed layout, exactly like
/// the reference. Slots start as the identity (shared by reference,
/// as with [List.filled]; the tree never mutates a slot in place, it
/// only replaces slots, so this matches the reference for immutable
/// values).
class SegmentTree<T> {
  /// Builds a tree over [array], combining with [combine].
  ///
  /// [identity] must be the identity of [combine]: it fills padding
  /// slots and is returned for empty trees and out-of-range recursion.
  SegmentTree(List<T> array, this._combine, this._identity)
      : _n = array.length {
    if (_n == 0) {
      _tree = [_identity];
    } else {
      _tree = List<T>.filled(4 * _n + 4, _identity);
      _build(_tree, array, 1, 0, _n - 1, _combine);
    }
  }

  /// A tree summing [array] with `+` and identity `0`.
  static SegmentTree<int> sumInts(List<int> array) =>
      SegmentTree<int>(array, (a, b) => a + b, 0);

  /// A tree summing [array] with `+` and identity `0.0`.
  static SegmentTree<double> sumDoubles(List<double> array) =>
      SegmentTree<double>(array, (a, b) => a + b, 0.0);

  /// A tree taking minima over [array] (identity: max int).
  ///
  /// Int-only like the reference, whose `min_tree` needs `Ord`
  /// (floats do not qualify); build float minima with the generic
  /// constructor instead.
  static SegmentTree<int> minInts(List<int> array) =>
      SegmentTree<int>(array, (a, b) => a <= b ? a : b, 0x7FFFFFFFFFFFFFFF);

  /// A tree taking maxima over [array] (identity: min int).
  ///
  /// Int-only like the reference, whose `max_tree` needs `Ord`.
  static SegmentTree<int> maxInts(List<int> array) => SegmentTree<int>(
      array, (a, b) => a >= b ? a : b, -0x7FFFFFFFFFFFFFFF - 1);

  final int _n;

  late final List<T> _tree;
  final T Function(T a, T b) _combine;
  final T _identity;

  /// The number of elements covered.
  int get length => _n;

  /// Whether the tree covers no elements.
  bool get isEmpty => _n == 0;

  /// Folds `array[left..=right]` with the combiner.
  ///
  /// Throws [ArgumentError] (`'left must be <= right'`) when the range
  /// is inverted and [RangeError] (`'right out of bounds'`) when
  /// [right] exceeds the array; an empty tree returns the identity
  /// for any range without throwing. Negative bounds throw
  /// [RangeError] (`'left out of bounds'`): the reference's `usize`
  /// domain cannot express them, so Dart fails closed.
  T query(int left, int right) {
    if (_n == 0) {
      return _identity;
    }
    if (left < 0) {
      throw RangeError('left out of bounds');
    }
    if (left > right) {
      throw ArgumentError('left must be <= right');
    }
    if (right >= _n) {
      throw RangeError('right out of bounds');
    }
    return _query(_tree, 1, 0, _n - 1, left, right, _combine, _identity);
  }

  /// Sets element [index] to [value].
  ///
  /// A no-op on an empty tree; throws [RangeError]
  /// (`'index out of bounds'`) past the end otherwise. Negative
  /// indices throw the same error: the reference's `usize` domain
  /// cannot express them, so Dart fails closed instead of corrupting
  /// slot zero.
  void update(int index, T value) {
    if (_n == 0) {
      return;
    }
    if (index < 0 || index >= _n) {
      throw RangeError('index out of bounds');
    }
    _update(_tree, 1, 0, _n - 1, index, value, _combine);
  }

  /// The current array, read back point by point.
  List<T> toArray() =>
      [for (var index = 0; index < _n; index++) query(index, index)];
}

void _build<T>(List<T> tree, List<T> values, int node, int left, int right,
    T Function(T a, T b) combine) {
  if (left == right) {
    tree[node] = values[left];
    return;
  }
  final mid = (left + right) ~/ 2;
  _build(tree, values, node * 2, left, mid, combine);
  _build(tree, values, node * 2 + 1, mid + 1, right, combine);
  tree[node] = combine(tree[node * 2], tree[node * 2 + 1]);
}

T _query<T>(List<T> tree, int node, int left, int right, int ql, int qr,
    T Function(T a, T b) combine, T identity) {
  if (right < ql || left > qr) {
    return identity;
  }
  if (ql <= left && right <= qr) {
    return tree[node];
  }
  final mid = (left + right) ~/ 2;
  final l = _query(tree, node * 2, left, mid, ql, qr, combine, identity);
  final r =
      _query(tree, node * 2 + 1, mid + 1, right, ql, qr, combine, identity);
  return combine(l, r);
}

void _update<T>(List<T> tree, int node, int left, int right, int index, T value,
    T Function(T a, T b) combine) {
  if (left == right) {
    tree[node] = value;
    return;
  }
  final mid = (left + right) ~/ 2;
  if (index <= mid) {
    _update(tree, node * 2, left, mid, index, value, combine);
  } else {
    _update(tree, node * 2 + 1, mid + 1, right, index, value, combine);
  }
  tree[node] = combine(tree[node * 2], tree[node * 2 + 1]);
}
