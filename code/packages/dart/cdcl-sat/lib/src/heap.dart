/// The VSIDS decision heap: a binary max-heap of variable indices
/// ordered by an external activity array, with in-place key
/// increase.
///
/// Public so the reference's own white-box tests port directly;
/// the reference keeps it crate-internal. Behavior is identical
/// either way.
library;

/// Marker for "this variable is not in the heap".
const int _absent = -1;

/// A binary max-heap of variable indices ordered by [activity], with
/// in-place key increase after a bump.
class VarHeap {
  VarHeap();

  /// The heap array: slot 0 is the most active variable.
  final List<int> _slots = [];

  /// Each variable's slot in [_slots], or [_absent].
  final List<int> _position = [];

  /// Makes room for variables `0..n` (none inserted yet).
  void growTo(int n) {
    while (_position.length < n) {
      _position.add(_absent);
    }
  }

  /// Whether variable [v] is currently in the heap.
  bool contains(int v) =>
      v >= 0 && v < _position.length && _position[v] != _absent;

  /// Whether the heap holds no variables.
  bool get isEmpty => _slots.isEmpty;

  /// Inserts variable [v] (no-op if already present).
  void insert(int v, List<double> activity) {
    growTo(v + 1);
    if (contains(v)) {
      return;
    }
    _position[v] = _slots.length;
    _slots.add(v);
    _siftUp(_slots.length - 1, activity);
  }

  /// Restores heap order after [v]'s activity went **up**
  /// (no-op if [v] is absent).
  void increased(int v, List<double> activity) {
    if (contains(v)) {
      _siftUp(_position[v], activity);
    }
  }

  /// Removes and returns the most active variable, or null when
  /// empty.
  int? popMax(List<double> activity) {
    if (_slots.isEmpty) {
      return null;
    }
    final top = _slots[0];
    final last = _slots.removeLast();
    _position[top] = _absent;
    if (_slots.isNotEmpty) {
      // Move the last element into the hole at the root, then let
      // it sink to where it belongs.
      _slots[0] = last;
      _position[last] = 0;
      _siftDown(0, activity);
    }
    return top;
  }

  /// Moves the element at [slot] up while it is more active than
  /// its parent.
  void _siftUp(int slot, List<double> activity) {
    final v = _slots[slot];
    while (slot > 0) {
      final parent = (slot - 1) ~/ 2;
      final p = _slots[parent];
      if (activity[v] <= activity[p]) {
        break;
      }
      _slots[slot] = p;
      _position[p] = slot;
      slot = parent;
    }
    _slots[slot] = v;
    _position[v] = slot;
  }

  /// Moves the element at [slot] down while a child is more active.
  void _siftDown(int slot, List<double> activity) {
    final v = _slots[slot];
    final n = _slots.length;
    while (true) {
      final left = 2 * slot + 1;
      if (left >= n) {
        break;
      }
      final right = left + 1;
      final child =
          right < n && activity[_slots[right]] > activity[_slots[left]]
              ? right
              : left;
      if (activity[_slots[child]] <= activity[v]) {
        break;
      }
      final c = _slots[child];
      _slots[slot] = c;
      _position[c] = slot;
      slot = child;
    }
    _slots[slot] = v;
    _position[v] = slot;
  }
}
