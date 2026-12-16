/// Persistent left-leaning red-black tree with order statistics.
///
/// The Dart lane of the Rust `red-black-tree` crate. [RBTree] is
/// persistent: [RBTree.insert] and [RBTree.delete] return new
/// trees and never mutate the receiver. The free functions
/// ([rbInsert], [rbDelete], [rotateLeft], [rotateRight], …) mirror
/// the source's public helpers, including their by-value
/// ownership — they mutate the tree they are given.
///
/// Values must be [Comparable], mirroring the source's `Ord`
/// bound. (`Comparable<dynamic>`, not `Comparable<T>`, so that
/// `int` — which is `Comparable<num>` — is accepted.) The
/// source's `Clone` bound has no Dart analogue: references are
/// shared structurally, and persistence comes from the explicit
/// deep clone in [RBTree.insert]/[RBTree.delete].

/// A node color.
enum Color {
  red,
  black,
}

/// A red-black tree node. The `value`, `color`, `left`, and
/// `right` fields are mutable, mirroring the source's public
/// fields; the subtree size stays private (also as in the
/// source) but still participates in `==`, like the derived
/// `PartialEq`.
final class RBNode<T> {
  /// A leaf holding [value] with color [color] (size 1).
  RBNode.new(this.value, this.color) : _size = 1;

  T value;
  Color color;
  RBNode<T>? left;
  RBNode<T>? right;
  int _size;

  @override
  bool operator ==(Object other) =>
      other is RBNode<T> &&
      other.value == value &&
      other.color == color &&
      other.left == left &&
      other.right == right &&
      other._size == _size;

  @override
  int get hashCode => Object.hash(value, color, left, right, _size);

  @override
  String toString() => 'RBNode($value $color)';
}

/// A persistent left-leaning red-black tree.
final class RBTree<T extends Comparable<dynamic>> {
  /// An empty tree (mirrors the source's `Default` impl).
  RBTree() : _root = null;

  RBTree._(this._root);

  /// An empty tree.
  factory RBTree.empty() => RBTree<T>._(null);

  RBNode<T>? _root;

  /// The root node, if any.
  RBNode<T>? root() => _root;

  /// A tree holding every value here plus [value]. Duplicate
  /// inserts are no-ops (the shape is unchanged).
  RBTree<T> insert(T value) => RBTree<T>._(rbInsert(_clone(_root), value));

  /// A tree holding every value here except [value]. Deleting a
  /// missing value keeps the set (the red-pushdown along the
  /// search path may still reshape, as in the source) but, like
  /// the source, may then violate the red-black invariants AND
  /// lose keys on later operations (verified source quirk:
  /// callers must only delete present values).
  RBTree<T> delete(T value) => RBTree<T>._(rbDelete(_clone(_root), value));

  /// The node holding [value], if any.
  RBNode<T>? search(T value) => rbSearch(_root, value);

  /// Whether [value] is in the tree.
  bool contains(T value) => search(value) != null;

  /// The least value, if any.
  T? minValue() => _bstMinValue(_root);

  /// The greatest value, if any.
  T? maxValue() => _bstMaxValue(_root);

  /// The greatest value strictly below [value], if any.
  T? predecessor(T value) => _bstPredecessor(_root, value);

  /// The least value strictly above [value], if any.
  T? successor(T value) => _bstSuccessor(_root, value);

  /// The k-th smallest value (1-based), or `null` when `k` is 0
  /// or past the end.
  T? kthSmallest(int k) => _bstKthSmallest(_root, k);

  /// Every value in ascending order.
  List<T> toSortedArray() => _bstToSortedArray(_root);

  /// Whether the tree satisfies every red-black invariant
  /// (black root, no red-red edge, equal black heights on every
  /// path, strict ordering, exact subtree sizes). Same body as
  /// the [isValidRb] free function (which the method name
  /// shadows here).
  bool isValidRb() {
    if (_root != null && _root!.color != Color.black) return false;
    return _validate<T>(_root, null, null) != null;
  }

  /// The number of black nodes on the left spine. Same body as
  /// the [blackHeight] free function (shadowed, as above).
  int blackHeight() {
    var height = 0;
    RBNode<T>? current = _root;
    while (current != null) {
      final node = current;
      if (node.color == Color.black) height += 1;
      current = node.left;
    }
    return height;
  }

  @override
  bool operator ==(Object other) => other is RBTree<T> && other._root == _root;

  @override
  int get hashCode => _root.hashCode;

  @override
  String toString() => 'RBTree(${toSortedArray()})';
}

/// Deep-clone a tree. [RBTree.insert]/[RBTree.delete] clone the
/// receiver first, mirroring the source's `self.root.clone()`.
RBNode<T>? _clone<T>(RBNode<T>? node) {
  if (node == null) return null;
  final out = RBNode<T>.new(node.value, node.color)
    ..left = _clone(node.left)
    ..right = _clone(node.right);
  out._size = node._size;
  return out;
}

// ---------------------------------------------------------------------------
// Public free functions (mirroring the source one by one)
// ---------------------------------------------------------------------------

/// Search for [value], returning its node if present.
RBNode<T>? rbSearch<T extends Comparable<dynamic>>(RBNode<T>? root, T value) {
  var current = root;
  while (current != null) {
    final node = current;
    final cmp = value.compareTo(node.value);
    if (cmp < 0) {
      current = node.left;
    } else if (cmp > 0) {
      current = node.right;
    } else {
      return node;
    }
  }
  return null;
}

/// Insert [value], returning the new root. The root is forced
/// black. Mutates [root] in place, mirroring the source's
/// by-value ownership (callers wanting persistence must clone
/// first, as [RBTree.insert] does). A `null` root grows a leaf,
/// so this never returns `null`.
RBNode<T>? rbInsert<T extends Comparable<dynamic>>(RBNode<T>? root, T value) {
  final out = _insertRec(root, value)!;
  out.color = Color.black;
  return out;
}

/// Delete [value], returning the new root (or `null` when the
/// tree empties). The surviving root is forced black. Mutates
/// [root] in place (same ownership note as [rbInsert]). Deleting
/// a missing value keeps the set but may corrupt the tree for
/// later operations (verified source quirk — see
/// [RBTree.delete]).
RBNode<T>? rbDelete<T extends Comparable<dynamic>>(RBNode<T>? root, T value) {
  final out = _deleteRec(root, value);
  if (out == null) return null;
  out.color = Color.black;
  return out;
}

/// Rebalance [root] after an insertion on the path beneath it.
RBNode<T>? rbFixInsert<T extends Comparable<dynamic>>(RBNode<T>? root) =>
    root == null ? null : _fixUp(root);

/// Rebalance [root] after a deletion on the path beneath it.
RBNode<T>? rbFixDelete<T extends Comparable<dynamic>>(RBNode<T>? root) =>
    root == null ? null : _fixUp(root);

/// Left rotation. The colors rotate with the nodes (the demoted
/// root reddens, the promoted child takes its color) and both
/// subtree sizes are refreshed. A missing right child is a
/// no-op returning [root] itself.
RBNode<T> rotateLeft<T>(RBNode<T> root) {
  final taken = root.right;
  if (taken == null) return root;
  final newRoot = taken;
  final rootColor = root.color;
  root.right = newRoot.left;
  root.color = Color.red;
  _updateSize(root);
  newRoot.left = root;
  newRoot.color = rootColor;
  _updateSize(newRoot);
  return newRoot;
}

/// Right rotation (mirror of [rotateLeft]).
RBNode<T> rotateRight<T>(RBNode<T> root) {
  final taken = root.left;
  if (taken == null) return root;
  final newRoot = taken;
  final rootColor = root.color;
  root.left = newRoot.right;
  root.color = Color.red;
  _updateSize(root);
  newRoot.right = root;
  newRoot.color = rootColor;
  _updateSize(newRoot);
  return newRoot;
}

RBNode<T>? _insertRec<T extends Comparable<dynamic>>(RBNode<T>? root, T value) {
  if (root == null) return RBNode<T>.new(value, Color.red);
  final node = root;
  final cmp = value.compareTo(node.value);
  if (cmp < 0) {
    node.left = _insertRec(_takeLeft(node), value);
  } else if (cmp > 0) {
    node.right = _insertRec(_takeRight(node), value);
  } else {
    return node;
  }
  return _fixUp(node);
}

RBNode<T>? _deleteRec<T extends Comparable<dynamic>>(RBNode<T>? root, T value) {
  if (root == null) return null;
  var node = root;

  if (value.compareTo(node.value) < 0) {
    if (!_isRed(node.left) && !_isRedLeft(node.left)) {
      node = _moveRedLeft(node);
    }
    node.left = _deleteRec(_takeLeft(node), value);
  } else {
    if (_isRed(node.left)) {
      node = rotateRight(node);
    }
    // NB: the source compares with `==` (PartialEq) here, not
    // the ordering — mirrored exactly.
    if (value == node.value && node.right == null) {
      return null;
    }
    if (!_isRed(node.right) && !_isRedLeft(node.right)) {
      node = _moveRedRight(node);
    }
    if (value == node.value) {
      final right = node.right;
      if (right == null) {
        // Unreachable: the early return above took the
        // `right.is_none()` case (the source's `expect`).
        throw StateError('right child exists');
      }
      node.right = null;
      final (successor, newRight) = _deleteMin(right);
      node.value = successor;
      node.right = newRight;
    } else {
      node.right = _deleteRec(_takeRight(node), value);
    }
  }

  return _fixUp(node);
}

(T, RBNode<T>?) _deleteMin<T extends Comparable<dynamic>>(RBNode<T> node) {
  if (node.left == null) {
    final right = node.right;
    node.right = null;
    return (node.value, right);
  }

  if (!_isRed(node.left) && !_isRedLeft(node.left)) {
    node = _moveRedLeft(node);
  }
  final left = node.left;
  if (left == null) {
    // Unreachable: [node] had a left child on entry and
    // [_moveRedLeft] preserves that (the source's `expect`).
    throw StateError('left child exists');
  }
  node.left = null;
  final (minValue, newLeft) = _deleteMin(left);
  node.left = newLeft;
  return (minValue, _fixUp(node));
}

RBNode<T> _moveRedLeft<T extends Comparable<dynamic>>(RBNode<T> node) {
  _flipColors(node);
  if (_isRedLeft(node.right)) {
    final right = node.right;
    if (right != null) {
      node.right = null;
      node.right = rotateRight(right);
    }
    node = rotateLeft(node);
    _flipColors(node);
  }
  return node;
}

RBNode<T> _moveRedRight<T extends Comparable<dynamic>>(RBNode<T> node) {
  _flipColors(node);
  if (_isRedLeft(node.left)) {
    node = rotateRight(node);
    _flipColors(node);
  }
  return node;
}

RBNode<T> _fixUp<T extends Comparable<dynamic>>(RBNode<T> node) {
  if (_isRed(node.right) && !_isRed(node.left)) {
    node = rotateLeft(node);
  }
  if (_isRed(node.left) && _isRedLeft(node.left)) {
    node = rotateRight(node);
  }
  if (_isRed(node.left) && _isRed(node.right)) {
    _flipColors(node);
  }
  _updateSize(node);
  return node;
}

void _flipColors<T>(RBNode<T> node) {
  node.color = node.color == Color.red ? Color.black : Color.red;
  final left = node.left;
  if (left != null) {
    left.color = left.color == Color.red ? Color.black : Color.red;
  }
  final right = node.right;
  if (right != null) {
    right.color = right.color == Color.red ? Color.black : Color.red;
  }
}

bool _isRed<T>(RBNode<T>? node) => node != null && node.color == Color.red;

bool _isRedLeft<T>(RBNode<T>? node) {
  final left = node?.left;
  return left != null && left.color == Color.red;
}

void _updateSize<T>(RBNode<T> node) {
  node._size = 1 + _rbSize(node.left) + _rbSize(node.right);
}

int _rbSize<T>(RBNode<T>? root) => root?._size ?? 0;

RBNode<T>? _takeLeft<T>(RBNode<T> node) {
  final left = node.left;
  node.left = null;
  return left;
}

RBNode<T>? _takeRight<T>(RBNode<T> node) {
  final right = node.right;
  node.right = null;
  return right;
}

/// The number of black nodes on the left spine of [root].
int blackHeight<T>(RBNode<T>? root) {
  var height = 0;
  var current = root;
  while (current != null) {
    final node = current;
    if (node.color == Color.black) height += 1;
    current = node.left;
  }
  return height;
}

/// Whether [root] satisfies every red-black invariant: a black
/// root, strict ordering, no red-red edge, equal black heights
/// on every path, and exact subtree sizes.
bool isValidRb<T extends Comparable<dynamic>>(RBNode<T>? root) {
  if (root != null && root.color != Color.black) return false;
  return _validate<T>(root, null, null) != null;
}

int? _validate<T extends Comparable<dynamic>>(RBNode<T>? node, T? min, T? max) {
  if (node == null) return 1;
  if (min != null && node.value.compareTo(min) <= 0) return null;
  if (max != null && node.value.compareTo(max) >= 0) return null;
  if (node.color == Color.red && (_isRed(node.left) || _isRed(node.right))) {
    return null;
  }
  final left = _validate(node.left, min, node.value);
  if (left == null) return null;
  final right = _validate(node.right, node.value, max);
  if (right == null) return null;
  if (left != right) return null;
  final expectedSize = 1 + _rbSize(node.left) + _rbSize(node.right);
  if (expectedSize != node._size) return null;
  return left + (node.color == Color.black ? 1 : 0);
}

T? _bstMinValue<T extends Comparable<dynamic>>(RBNode<T>? root) {
  var current = root;
  while (current != null) {
    final node = current;
    if (node.left == null) return node.value;
    current = node.left;
  }
  return null;
}

T? _bstMaxValue<T extends Comparable<dynamic>>(RBNode<T>? root) {
  var current = root;
  while (current != null) {
    final node = current;
    if (node.right == null) return node.value;
    current = node.right;
  }
  return null;
}

T? _bstPredecessor<T extends Comparable<dynamic>>(RBNode<T>? root, T value) {
  var current = root;
  T? best;
  while (current != null) {
    final node = current;
    if (value.compareTo(node.value) > 0) {
      best = node.value;
      current = node.right;
    } else {
      current = node.left;
    }
  }
  return best;
}

T? _bstSuccessor<T extends Comparable<dynamic>>(RBNode<T>? root, T value) {
  var current = root;
  T? best;
  while (current != null) {
    final node = current;
    if (value.compareTo(node.value) < 0) {
      best = node.value;
      current = node.left;
    } else {
      current = node.right;
    }
  }
  return best;
}

T? _bstKthSmallest<T extends Comparable<dynamic>>(RBNode<T>? root, int k) {
  if (k == 0) return null;
  if (root == null) return null;
  final leftSize = _rbSize(root.left);
  if (k == leftSize + 1) return root.value;
  if (k <= leftSize) return _bstKthSmallest(root.left, k);
  return _bstKthSmallest(root.right, k - leftSize - 1);
}

List<T> _bstToSortedArray<T extends Comparable<dynamic>>(RBNode<T>? root) {
  final out = <T>[];
  _bstInorder(root, out);
  return out;
}

void _bstInorder<T extends Comparable<dynamic>>(RBNode<T>? root, List<T> out) {
  if (root == null) return;
  _bstInorder(root.left, out);
  out.add(root.value);
  _bstInorder(root.right, out);
}
