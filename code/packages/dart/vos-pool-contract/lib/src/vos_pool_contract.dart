library;

// SPDX-License-Identifier: Apache-2.0
//
// The fixed-id pool interface (VOS-C01c, VOS11): the result enums
// plus the [Pool] interface that pool implementations satisfy. It
// contains no pool implementation. A pool tracks which ids in the
// fixed range are free; the resource named by an id belongs to the
// spine and its resource-specific leaf.
//
// Every operation is by-value and total. A missing resource, an
// already-free id, and an out-of-range id are ordinary enum
// results; no input panics.
//
// Fidelity notes: the reference trait methods are static (no
// receiver); Dart has no abstract statics, so they are instance
// methods on the interface — implementability, not call shape, is
// the contract. `Alloc.id` validates the `u8` range and throws
// [ArgumentError] outside it: the reference type system makes
// out-of-range ids unconstructible, and the Dart port fails closed
// instead.

/// The result of an allocation request.
///
/// [AllocEmpty] is returned exactly when no valid id is free.
/// [AllocId] names one id in `0..B` that was free before the
/// operation and is allocated afterwards.
sealed class Alloc {
  const Alloc._();

  /// No free identifier exists.
  static const empty = AllocEmpty();

  /// One identifier has been allocated.
  ///
  /// Throws [ArgumentError] when [id] is outside the
  /// reference `u8` range.
  factory Alloc.id(int id) {
    if (id < 0 || id > 255) {
      throw ArgumentError.value(id, 'id', 'must be a u8 (0..255)');
    }
    return AllocId._(id);
  }
}

/// No free identifier exists.
final class AllocEmpty extends Alloc {
  const AllocEmpty() : super._();

  @override
  bool operator ==(Object other) => other is AllocEmpty;

  @override
  int get hashCode => 0;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Empty';
}

/// One identifier has been allocated.
final class AllocId extends Alloc {
  const AllocId._(this.id) : super._();

  /// The allocated identifier, in `0..255`.
  final int id;

  @override
  bool operator ==(Object other) => other is AllocId && other.id == id;

  @override
  int get hashCode => id;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Id($id)';
}

/// The result of returning an identifier to the free set.
sealed class Free {
  const Free._();

  /// The identifier was allocated and is now free.
  static const freed = FreeFreed();

  /// The identifier was already free, so the state did not change.
  static const unchanged = FreeUnchanged();

  /// The identifier is outside `0..B`, so the state did not change.
  static const outOfRange = FreeOutOfRange();
}

/// The identifier was allocated and is now free.
final class FreeFreed extends Free {
  const FreeFreed() : super._();

  @override
  bool operator ==(Object other) => other is FreeFreed;

  @override
  int get hashCode => 1;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Freed';
}

/// The identifier was already free, so the state did not change.
final class FreeUnchanged extends Free {
  const FreeUnchanged() : super._();

  @override
  bool operator ==(Object other) => other is FreeUnchanged;

  @override
  int get hashCode => 2;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Unchanged';
}

/// The identifier is outside `0..B`, so the state did not change.
final class FreeOutOfRange extends Free {
  const FreeOutOfRange() : super._();

  @override
  bool operator ==(Object other) => other is FreeOutOfRange;

  @override
  int get hashCode => 3;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'OutOfRange';
}

/// Fixed-id pool interface. The state is owned by one field of
/// the kernel record, and every transition takes and returns it
/// by value (VOS01 1.1).
abstract interface class Pool<S> {
  /// The fixed shape and id range. The contract pins `B = 8`
  /// (VOS11 0).
  int get b;

  /// Make all ids in `0..B` available.
  S init();

  /// Allocate one free id, or report that the pool is empty.
  (Alloc, S) alloc(S state);

  /// Return `id` to the free set, reporting duplicates and
  /// out-of-range ids.
  (Free, S) free(S state, int id);
}
