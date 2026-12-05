/// Rope tree: chunked string storage with concat, split, indexing,
/// editing, and rebalance. All positions count Unicode scalar values
/// (runes), like the reference's `char` indexing.
library;

/// A node of a [Rope] tree: a [LeafNode] chunk or an [InternalNode].
///
/// The reference wraps these payloads in a `RopeNode` enum; Dart
/// flattens the newtype (same construction shapes, same equality and
/// depth/balance outcomes).
sealed class RopeNode {
  const RopeNode();
}

/// A leaf holding one string chunk.
final class LeafNode extends RopeNode {
  /// Wraps [chunk].
  const LeafNode(this.chunk);

  /// The stored text.
  final String chunk;

  @override
  bool operator ==(Object other) => other is LeafNode && other.chunk == chunk;

  @override
  int get hashCode => chunk.hashCode;
}

/// An internal node joining [left] and [right].
///
/// [weight] is the caller-provided left weight; [concat] sets it to
/// the left length, like the reference.
final class InternalNode extends RopeNode {
  /// Joins [left] and [right] with [weight].
  const InternalNode(this.weight, this.left, this.right);

  /// The left weight.
  final int weight;

  /// The left subtree.
  final RopeNode left;

  /// The right subtree.
  final RopeNode right;

  @override
  bool operator ==(Object other) =>
      other is InternalNode &&
      other.weight == weight &&
      other.left == left &&
      other.right == right;

  @override
  int get hashCode => Object.hash(weight, left, right);
}

int _nodeDepth(RopeNode node) => switch (node) {
      LeafNode() => 0,
      InternalNode(:final left, :final right) =>
        1 + _max(_nodeDepth(left), _nodeDepth(right)),
    };

bool _nodeIsBalanced(RopeNode node) => switch (node) {
      LeafNode() => true,
      InternalNode(:final left, :final right) =>
        (_nodeDepth(left) - _nodeDepth(right)).abs() <= 1 &&
            _nodeIsBalanced(left) &&
            _nodeIsBalanced(right),
    };

int _max(int a, int b) => a >= b ? a : b;

void _nodeToString(RopeNode node, StringBuffer out) {
  switch (node) {
    case LeafNode(:final chunk):
      out.write(chunk);
    case InternalNode(:final left, :final right):
      _nodeToString(left, out);
      _nodeToString(right, out);
  }
}

/// A rope: chunked text with structural sharing.
///
/// Equality is structural (same tree shape, chunks, weights, and
/// length), like the reference's derived `PartialEq`: two ropes with
/// equal text but different shapes are unequal.
final class Rope {
  const Rope._(this._root, this._len);

  /// The empty rope.
  factory Rope.empty() => const Rope._(null, 0);

  /// A single-chunk rope over [s] (empty for `''`).
  factory Rope.fromString(String s) {
    if (s.isEmpty) {
      return Rope.empty();
    }
    return Rope._(LeafNode(s), s.runes.length);
  }

  final RopeNode? _root;
  final int _len;

  /// The number of scalar values stored.
  int get length => _len;

  /// Whether no scalar values are stored.
  bool get isEmpty => _len == 0;

  /// The scalar at [i] as a string, or null past the end.
  String? index(int i) {
    final chars = toString().runes.toList();
    if (i < 0 || i >= chars.length) return null;
    return String.fromCharCode(chars[i]);
  }

  /// The text in `[start, end)`, clamped; `''` when empty/inverted.
  String substring(int start, int end) {
    final chars = toString().runes.toList();
    final clampedStart = _clampIndex(start, chars.length);
    final clampedEnd = _clampIndex(end, chars.length);
    if (clampedStart >= clampedEnd) {
      return '';
    }
    return String.fromCharCodes(chars.sublist(clampedStart, clampedEnd));
  }

  /// The tree depth (0 for leaves and the empty rope).
  int depth() {
    final root = _root;
    return root == null ? 0 : _nodeDepth(root);
  }

  /// Whether every subtree balances within one level.
  bool isBalanced() {
    final root = _root;
    return root == null ? true : _nodeIsBalanced(root);
  }

  /// The flattened text.
  @override
  String toString() => ropeToString(this);

  @override
  bool operator ==(Object other) =>
      other is Rope && other._len == _len && other._root == _root;

  @override
  int get hashCode => Object.hash(_root, _len);
}

/// A single-chunk rope over [s] (empty for `''`).
Rope ropeFromString(String s) => Rope.fromString(s);

/// The empty rope.
Rope ropeEmpty() => Rope.empty();

/// The number of scalar values stored in [rope].
int length(Rope rope) => rope.length;

/// The scalar at [i] as a string, or null past the end.
String? index(Rope rope, int i) => rope.index(i);

/// The scalar at [i] as a string, or null past the end.
String? ropeIndex(Rope rope, int i) => index(rope, i);

/// The flattened text of [rope].
String ropeToString(Rope rope) {
  final out = StringBuffer();
  final root = rope._root;
  if (root != null) {
    _nodeToString(root, out);
  }
  return out.toString();
}

/// Joins [left] and [right] (either may be empty).
Rope concat(Rope left, Rope right) {
  final leftRoot = left._root;
  final rightRoot = right._root;
  if (leftRoot == null) {
    return Rope._(rightRoot, right._len);
  }
  if (rightRoot == null) {
    return Rope._(leftRoot, left._len);
  }
  return Rope._(
      InternalNode(left._len, leftRoot, rightRoot), left._len + right._len);
}

/// Splits [rope] at scalar index [i] (clamped to the length).
///
/// Both parts are fresh single-chunk ropes, like the reference.
(Rope, Rope) split(Rope rope, int i) {
  final chars = rope.toString().runes.toList();
  final splitAt = _clampIndex(i, chars.length);
  final left = String.fromCharCodes(chars.sublist(0, splitAt));
  final right = String.fromCharCodes(chars.sublist(splitAt));
  return (Rope.fromString(left), Rope.fromString(right));
}

/// Inserts [s] at scalar index [i] (clamped by [split]).
Rope insert(Rope rope, int i, String s) {
  final parts = split(rope, i);
  return concat(concat(parts.$1, Rope.fromString(s)), parts.$2);
}

/// Deletes [length] scalars at [start] (both clamped; a negative
/// [length] deletes nothing, since the `usize` domain cannot express
/// it).
Rope delete(Rope rope, int start, int length) {
  final chars = rope.toString().runes.toList();
  final clampedStart = _clampIndex(start, chars.length);
  final kept = length < 0 ? 0 : length;
  final end = _clampIndex(clampedStart + kept, chars.length);
  final left = String.fromCharCodes(chars.sublist(0, clampedStart));
  final right = String.fromCharCodes(chars.sublist(end));
  return concat(Rope.fromString(left), Rope.fromString(right));
}

/// The text of [rope] in `[start, end)`, clamped; `''` when
/// empty or inverted.
String substring(Rope rope, int start, int end) => rope.substring(start, end);

/// Clamps [i] into `[0, len]` (negatives to 0, like the other clamps).
int _clampIndex(int i, int len) => i < 0 ? 0 : (i > len ? len : i);

/// The tree depth of [rope] (0 for the empty rope).
int depth(Rope rope) => rope.depth();

/// Whether [rope] balances within one level everywhere (true when empty).
bool isBalanced(Rope rope) => rope.isBalanced();

/// Rebuilds [rope] as a balanced tree over the same text.
Rope rebalance(Rope rope) => _buildBalanced(ropeToString(rope));

Rope _buildBalanced(String text) {
  final chars = text.runes.toList();
  if (chars.isEmpty) {
    return Rope.empty();
  }
  return _buildBalancedFromChars(chars);
}

Rope _buildBalancedFromChars(List<int> chars) {
  // Every caller passes a non-empty list (the entry point filters
  // empties; recursion splits lengths >= 2), so this arm is
  // unreachable -- the reference's identical guard is dead too.
  // coverage:ignore-start
  if (chars.isEmpty) {
    return Rope.empty();
  }
  // coverage:ignore-end
  if (chars.length <= 1) {
    return Rope.fromString(String.fromCharCodes(chars));
  }
  final mid = chars.length ~/ 2;
  final left = _buildBalancedFromChars(chars.sublist(0, mid));
  final right = _buildBalancedFromChars(chars.sublist(mid));
  return concat(left, right);
}
