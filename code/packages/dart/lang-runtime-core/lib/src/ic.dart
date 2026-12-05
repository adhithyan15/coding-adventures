/// Inline-cache machinery, generic over per-language entry shape.
///
/// The Dart lane of the reference `ic` module: the
/// Uninit→Monomorphic→Polymorphic→Megamorphic state machine plus
/// the `ICId`/`ClassId` newtypes and the [ICInvalidator] bridge.
library;

import 'dart:math' show min;

/// Maximum entries before an IC transitions to `Megamorphic`.
const int maxPicEntries = 4;

/// Lifecycle state of an [InlineCache].
///
/// Ordered by specialisation quality; never moves backwards on its
/// own — only invalidation resets to [Uninit].
enum ICState {
  /// No observations recorded yet.
  Uninit,

  /// Exactly one shape observed.
  Monomorphic,

  /// 2..=`maxPicEntries` shapes observed.
  Polymorphic,

  /// More than `maxPicEntries` shapes observed. Terminal.
  Megamorphic;

  /// `true` if the IC has at least one observed shape and could
  /// support a fast-path dispatch.
  bool isWarm() => this == Monomorphic || this == Polymorphic;
}

/// Per-call-site cache of recently observed shapes and targets.
///
/// Entries live in a fixed-size list of [maxPicEntries] slots.
/// Fields are private so the state machine's invariants can't be
/// desynchronised by direct writes.
class InlineCache<E> {
  /// Construct a fresh IC in [ICState.Uninit].
  InlineCache()
      : _entries = List<E?>.filled(maxPicEntries, null),
        _state = ICState.Uninit,
        _hitCount = 0,
        _missCount = 0;

  final List<E?> _entries;
  ICState _state;
  int _hitCount;
  int _missCount;

  /// Read-only view of the stored entries. `null` slots are unused.
  List<E?> get entries => List.unmodifiable(_entries);

  /// Lifecycle state — `Uninit` until the first observation.
  ICState get state => _state;

  /// Hits since last invalidation.
  int get hitCount => _hitCount;

  /// Misses since last invalidation.
  int get missCount => _missCount;

  /// Number of entries currently stored.
  int get length => _entries.where((e) => e != null).length;

  /// `true` if no entries are stored.
  bool get isEmpty => length == 0;

  /// Record a new observation; advance the state machine.
  ///
  /// Returns `true` if the entry was installed, `false` if the
  /// cache is megamorphic (entry dropped). The caller must ensure
  /// the shape isn't already present (entries are opaque here).
  bool record(E entry) {
    if (_state == ICState.Megamorphic) {
      return false;
    }
    // Find the first empty slot.
    for (var i = 0; i < _entries.length; i++) {
      if (_entries[i] == null) {
        _entries[i] = entry;
        _state = length == 1 ? ICState.Monomorphic : ICState.Polymorphic;
        return true;
      }
    }
    // No empty slot — transition to mega. Entries are kept for
    // inspectability.
    _state = ICState.Megamorphic;
    return false;
  }

  /// Reset the cache to [ICState.Uninit] (class redefinition or
  /// other invalidation events). Counters reset too.
  void invalidate() {
    for (var i = 0; i < _entries.length; i++) {
      _entries[i] = null;
    }
    _state = ICState.Uninit;
    _hitCount = 0;
    _missCount = 0;
  }

  /// Note a cache hit. Saturates at 2³²−1 like the reference's
  /// `saturating_add` (via `min`, since the saturated arm would
  /// need 2³² hits to observe).
  void noteHit() {
    _hitCount = min(_hitCount + 1, 0xFFFFFFFF);
  }

  /// Note a cache miss. Saturates at 2³²−1 (see [noteHit]).
  void noteMiss() {
    _missCount = min(_missCount + 1, 0xFFFFFFFF);
  }
}

/// Compile-time-assigned identifier for a single inline cache.
class ICId implements Comparable<ICId> {
  /// Create an id from its raw value.
  const ICId(this.value);

  /// The raw id.
  final int value;

  @override
  int compareTo(ICId other) => value.compareTo(other.value);

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator <(ICId other) => value < other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator <=(ICId other) => value <= other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator >(ICId other) => value > other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator >=(ICId other) => value >= other.value;

  @override
  bool operator ==(Object other) => other is ICId && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'ic#$value';
}

/// Per-language opaque class identifier used as IC keys.
class ClassId implements Comparable<ClassId> {
  /// Create an id from its raw value.
  const ClassId(this.value);

  /// The raw id.
  final int value;

  @override
  int compareTo(ClassId other) => value.compareTo(other.value);

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator <(ClassId other) => value < other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator <=(ClassId other) => value <= other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator >(ClassId other) => value > other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator >=(ClassId other) => value >= other.value;

  @override
  bool operator ==(Object other) => other is ClassId && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'cls#$value';
}

/// Callback bridge for cache invalidation.
///
/// The runtime owns the IC side-table; the binding requests
/// invalidation through this interface.
abstract class ICInvalidator {
  /// Reset a specific IC to `Uninit`.
  void invalidateIc(ICId ic);

  /// Reset every IC keyed on [cls] to `Uninit`.
  void invalidateClass(ClassId cls);
}
