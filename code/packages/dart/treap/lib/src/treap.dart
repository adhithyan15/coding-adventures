/// A treap: a binary search tree that stays balanced by
/// heap-ordering every node on a random priority, ported from the
/// `treap` Rust crate. All updates are persistent (they return new
/// trees; the inputs never change), order statistics ride the
/// subtree sizes, and unknown keys simply miss. Keys need a total
/// order ([Comparable]); the reference's `Ord` bound maps to it.
library;

/// Process-global priority draws, matching the reference's atomic
/// seed value, increment, xorshift, multiplier, and scaling
/// exactly (the first three draws are probe-verified bit for
/// bit). Single-threaded Dart needs no atomics; isolates do not
/// share this counter.
int _prioritySeed = 0x9E3779B9;

double _nextPriority() {
  var state = _prioritySeed;
  _prioritySeed = (_prioritySeed + 0x9E3779B9) & 0xFFFFFFFF;
  state ^= state >> 13;
  state ^= (state << 17) & 0xFFFFFFFF;
  state ^= state >> 5;
  final mixed = (state * 0x85EBCA6B) & 0xFFFFFFFF;
  return mixed.toDouble() / 4294967295.0;
}

/// The reference `{:?}` for `f64`: Dart spells infinities
/// `Infinity` (Rust: `inf`) and always signs positive exponents
/// (`1e+100` vs Rust's `1e100`), so both are normalized. Shortest
/// round-trip digits otherwise agree (probed over subnormals,
/// extremes, and thirds).
String _debugDouble(double value) {
  if (value.isInfinite) {
    return value.isNegative ? '-inf' : 'inf';
  }
  return value.toString().replaceAll('e+', 'e');
}

/// One treap node: an ordered key, a heap priority, two children,
/// and the cached subtree size.
class TreapNode<K> {
  /// A single-node tree. Children start empty and the size is 1.
  TreapNode(this.key, this.priority);

  TreapNode._withSize(
    this.key,
    this.priority,
    this.left,
    this.right,
    this._size,
  );

  /// The ordered key.
  K key;

  /// The heap priority (higher wins; NaN sinks: every comparison
  /// against it is false on both sides).
  double priority;

  /// The left subtree (keys less than or equal to [key]).
  TreapNode<K>? left;

  /// The right subtree (keys greater than [key]).
  TreapNode<K>? right;

  int _size = 1;

  /// The reference `Debug` spelling. Keys render through
  /// `toString`, which matches `{:?}` for integers; string keys
  /// render unquoted (Dart has no `Debug` bound to mirror).
  String get debugName =>
      'TreapNode { key: $key, priority: ${_debugDouble(priority)}, '
      'left: ${_debugOpt(left)}, right: ${_debugOpt(right)}, size: $_size }';

  @override
  String toString() => debugName;

  @override
  bool operator ==(Object other) =>
      other is TreapNode<K> &&
      other.key == key &&
      other.priority == priority &&
      other.left == left &&
      other.right == right &&
      other._size == _size;

  @override
  int get hashCode => Object.hash(key, priority, left, right, _size);
}

String _debugOpt<K>(TreapNode<K>? node) =>
    node == null ? 'None' : 'Some(${node.debugName})';

TreapNode<K>? _clone<K>(TreapNode<K>? node) => node == null
    ? null
    : TreapNode<K>._withSize(
        node.key,
        node.priority,
        _clone(node.left),
        _clone(node.right),
        node._size,
      );

/// An immutable treap over ordered keys.
class Treap<K extends Comparable<dynamic>> {
  /// An empty treap.
  Treap() : _root = null;

  /// An empty treap (the reference's `empty`, next to `Default`).
  Treap.empty() : _root = null;

  Treap._(this._root);

  final TreapNode<K>? _root;

  /// The root subtree (a copy: the reference lends a borrow, and
  /// the port snapshots every returned borrow instead).
  TreapNode<K>? root() => _clone(_root);

  /// Inserts [key], drawing a priority when [priority] is null.
  /// Reinserting a key changes nothing, whatever the priority.
  Treap<K> insert(K key, [double? priority]) {
    final resolved = priority ?? _nextPriority();
    return Treap._(_insertRec(_clone(_root), key, resolved));
  }

  /// Deletes [key]; a missing key changes nothing.
  Treap<K> delete(K key) => Treap._(_deleteRec(_clone(_root), key));

  /// The subtree rooted at [key] (a copy), or null when missing.
  TreapNode<K>? search(K key) => _clone(_searchRec(_root, key));

  /// Whether [key] is present.
  bool contains(K key) => search(key) != null;

  /// Splits into keys less than or equal to [key] and keys
  /// greater than [key].
  (Treap<K>, Treap<K>) split(K key) {
    final parts = _splitRec(_clone(_root), key);
    return (Treap._(parts.$1), Treap._(parts.$2));
  }

  /// Merges two treaps whose keys do not interleave (every left
  /// key precedes every right key). The result keeps the left
  /// operand's ordering.
  static Treap<T> merge<T extends Comparable<dynamic>>(
    Treap<T> left,
    Treap<T> right,
  ) =>
      Treap._(_mergeRec(_clone(left._root), _clone(right._root)));

  /// The least key, or null when empty.
  K? minKey() => _minKey(_root);

  /// The greatest key, or null when empty.
  K? maxKey() => _maxKey(_root);

  /// The greatest key strictly below [key], or null.
  K? predecessor(K key) => _predecessor(_root, key);

  /// The least key strictly above [key], or null.
  K? successor(K key) => _successor(_root, key);

  /// The 1-based k-th smallest key (k = 0 finds nothing).
  K? kthSmallest(int k) => _kthSmallest(_root, k);

  /// Every key, ascending.
  List<K> toSortedArray() => _toSortedArray(_root);

  /// Whether BST order, heap order, and sizes all hold.
  bool isValidTreap() => _validate<K>(_root, null, null, null) != null;

  /// The longest root-to-leaf path in edges (-1 when empty).
  int height() => _height(_root);

  /// The number of keys.
  int size() => _sizeOf(_root);

  /// The reference `Debug` spelling.
  String get debugName => 'Treap { root: ${_debugOpt(_root)} }';

  @override
  String toString() => debugName;

  @override
  bool operator ==(Object other) => other is Treap<K> && other._root == _root;

  @override
  int get hashCode => _root.hashCode;
}

/// Searches [root] for [key], returning the subtree (a copy) or
/// null when missing.
TreapNode<K>? treapSearch<K extends Comparable<dynamic>>(
  TreapNode<K>? root,
  K key,
) =>
    _clone(_searchRec(root, key));

/// Inserts [key] into [root] (drawing a priority when [priority]
/// is null) and returns the new root. The input is cloned first:
/// the reference takes ownership, which Dart spells as a copy.
TreapNode<K>? treapInsert<K extends Comparable<dynamic>>(
  TreapNode<K>? root,
  K key, [
  double? priority,
]) {
  final resolved = priority ?? _nextPriority();
  return _insertRec(_clone(root), key, resolved);
}

/// Deletes [key] from a copy of [root] and returns the new root.
TreapNode<K>? treapDelete<K extends Comparable<dynamic>>(
  TreapNode<K>? root,
  K key,
) =>
    _deleteRec(_clone(root), key);

/// Splits a copy of [root] into keys less than or equal to [key]
/// and keys greater than [key].
(TreapNode<K>?, TreapNode<K>?) treapSplit<K extends Comparable<dynamic>>(
  TreapNode<K>? root,
  K key,
) =>
    _splitRec(_clone(root), key);

/// Merges copies of [left] and [right] (every left key precedes
/// every right key) into one tree.
TreapNode<K>? treapMerge<K extends Comparable<dynamic>>(
  TreapNode<K>? left,
  TreapNode<K>? right,
) =>
    _mergeRec(_clone(left), _clone(right));

/// The least key, or null when empty.
K? treapMinKey<K extends Comparable<dynamic>>(TreapNode<K>? root) =>
    _minKey(root);

/// The greatest key, or null when empty.
K? treapMaxKey<K extends Comparable<dynamic>>(TreapNode<K>? root) =>
    _maxKey(root);

/// The longest root-to-leaf path in edges (-1 when empty).
int treapHeight<K>(TreapNode<K>? root) => _height(root);

/// The number of keys (read off the cached root size).
int treapSize<K>(TreapNode<K>? root) => _sizeOf(root);

/// Whether BST order, heap order, and sizes all hold.
bool isValidTreap<K extends Comparable<dynamic>>(TreapNode<K>? root) =>
    _validate<K>(root, null, null, null) != null;

TreapNode<K>? _searchRec<K extends Comparable<dynamic>>(
  TreapNode<K>? root,
  K key,
) {
  var current = root;
  while (current != null) {
    final order = key.compareTo(current.key);
    if (order < 0) {
      current = current.left;
    } else if (order > 0) {
      current = current.right;
    } else {
      return current;
    }
  }
  return null;
}

TreapNode<K>? _insertRec<K extends Comparable<dynamic>>(
  TreapNode<K>? root,
  K key,
  double priority,
) {
  if (root == null) {
    return TreapNode(key, priority);
  }
  final order = key.compareTo(root.key);
  if (order < 0) {
    root.left = _insertRec(root.left, key, priority);
    final left = root.left;
    if (left != null && left.priority > root.priority) {
      root = _rotateRight(root);
    }
  } else if (order > 0) {
    root.right = _insertRec(root.right, key, priority);
    final right = root.right;
    if (right != null && right.priority > root.priority) {
      root = _rotateLeft(root);
    }
  } else {
    return root;
  }
  _updateMetadata(root);
  return root;
}

TreapNode<K>? _deleteRec<K extends Comparable<dynamic>>(
  TreapNode<K>? root,
  K key,
) {
  if (root == null) {
    return null;
  }
  final order = key.compareTo(root.key);
  if (order < 0) {
    root.left = _deleteRec(root.left, key);
    _updateMetadata(root);
    return root;
  }
  if (order > 0) {
    root.right = _deleteRec(root.right, key);
    _updateMetadata(root);
    return root;
  }
  return _mergeRec(root.left, root.right);
}

(TreapNode<K>?, TreapNode<K>?) _splitRec<K extends Comparable<dynamic>>(
  TreapNode<K>? root,
  K key,
) {
  if (root == null) {
    return (null, null);
  }
  if (key.compareTo(root.key) < 0) {
    final parts = _splitRec(root.left, key);
    root.left = parts.$2;
    _updateMetadata(root);
    return (parts.$1, root);
  }
  final parts = _splitRec(root.right, key);
  root.right = parts.$1;
  _updateMetadata(root);
  return (root, parts.$2);
}

TreapNode<K>? _mergeRec<K extends Comparable<dynamic>>(
  TreapNode<K>? left,
  TreapNode<K>? right,
) {
  if (left == null) {
    return right;
  }
  if (right == null) {
    return left;
  }
  // Ties keep the left root up (non-strict, as referenced).
  if (left.priority >= right.priority) {
    left.right = _mergeRec(left.right, right);
    _updateMetadata(left);
    return left;
  }
  right.left = _mergeRec(left, right.left);
  _updateMetadata(right);
  return right;
}

TreapNode<K> _rotateLeft<K>(TreapNode<K> root) {
  final newRoot = root.right;
  // Unreachable by proof: both call sites rotate only under an
  // existence guard for this same child, and the node is owned
  // (never shared), so the child is still there.
  if (newRoot == null) {
    return root;
  }
  root.right = newRoot.left;
  _updateMetadata(root);
  newRoot.left = root;
  _updateMetadata(newRoot);
  return newRoot;
}

TreapNode<K> _rotateRight<K>(TreapNode<K> root) {
  final newRoot = root.left;
  // Unreachable by proof: both call sites rotate only under an
  // existence guard for this same child, and the node is owned
  // (never shared), so the child is still there.
  if (newRoot == null) {
    return root;
  }
  root.left = newRoot.right;
  _updateMetadata(root);
  newRoot.right = root;
  _updateMetadata(newRoot);
  return newRoot;
}

void _updateMetadata<K>(TreapNode<K> node) {
  node._size = 1 + _sizeOf(node.left) + _sizeOf(node.right);
}

K? _minKey<K extends Comparable<dynamic>>(TreapNode<K>? root) {
  var current = root;
  while (current != null) {
    if (current.left == null) {
      return current.key;
    }
    current = current.left;
  }
  return null;
}

K? _maxKey<K extends Comparable<dynamic>>(TreapNode<K>? root) {
  var current = root;
  while (current != null) {
    if (current.right == null) {
      return current.key;
    }
    current = current.right;
  }
  return null;
}

int _height<K>(TreapNode<K>? root) {
  if (root == null) {
    return -1;
  }
  final left = _height(root.left);
  final right = _height(root.right);
  return 1 + (left > right ? left : right);
}

int _sizeOf<K>(TreapNode<K>? root) => root == null ? 0 : root._size;

/// Validates BST order (left at or below, right strictly above),
/// heap order (children at or below the parent), and every cached
/// size, returning the recomputed size or null when invalid.
int? _validate<K extends Comparable<dynamic>>(
  TreapNode<K>? node,
  K? min,
  K? max,
  double? parentPriority,
) {
  if (node == null) {
    return 0;
  }
  if (min != null && node.key.compareTo(min) <= 0) {
    return null;
  }
  if (max != null && node.key.compareTo(max) > 0) {
    return null;
  }
  if (parentPriority != null && node.priority > parentPriority) {
    return null;
  }
  final left = _validate(node.left, min, node.key, node.priority);
  if (left == null) {
    return null;
  }
  final right = _validate(node.right, node.key, max, node.priority);
  if (right == null) {
    return null;
  }
  if (node._size != 1 + left + right) {
    return null;
  }
  return 1 + left + right;
}

K? _predecessor<K extends Comparable<dynamic>>(TreapNode<K>? root, K key) {
  var current = root;
  K? best;
  while (current != null) {
    if (key.compareTo(current.key) > 0) {
      best = current.key;
      current = current.right;
    } else {
      current = current.left;
    }
  }
  return best;
}

K? _successor<K extends Comparable<dynamic>>(TreapNode<K>? root, K key) {
  var current = root;
  K? best;
  while (current != null) {
    if (key.compareTo(current.key) < 0) {
      best = current.key;
      current = current.left;
    } else {
      current = current.right;
    }
  }
  return best;
}

K? _kthSmallest<K extends Comparable<dynamic>>(TreapNode<K>? root, int k) {
  if (k == 0) {
    return null;
  }
  if (root == null) {
    return null;
  }
  final leftSize = _sizeOf(root.left);
  if (k == leftSize + 1) {
    return root.key;
  }
  if (k <= leftSize) {
    return _kthSmallest(root.left, k);
  }
  return _kthSmallest(root.right, k - leftSize - 1);
}

List<K> _toSortedArray<K extends Comparable<dynamic>>(TreapNode<K>? root) {
  final out = <K>[];
  if (root != null) {
    _inorder(root, out);
  }
  return out;
}

void _inorder<K extends Comparable<dynamic>>(TreapNode<K>? root, List<K> out) {
  if (root != null) {
    _inorder(root.left, out);
    out.add(root.key);
    _inorder(root.right, out);
  }
}
