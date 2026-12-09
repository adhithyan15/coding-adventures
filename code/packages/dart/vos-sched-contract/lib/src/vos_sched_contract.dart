library;

// SPDX-License-Identifier: Apache-2.0
//
// The scheduler interface (VOS-010, spec VOS10): the outcome
// enums plus the [Sched] interface every scheduler implements.
// It contains no scheduler.
//
// A scheduler remembers which threads are ready to run and,
// when asked, chooses one of them. Thread number `t` has
// priority `t`: higher ids win. Every operation has the
// by-value shape `op(State, In) -> (Out, State)`: total,
// errors as values, never panics, new state returned instead
// of mutating the old one.
//
// Fidelity notes: the reference trait methods are static (no
// receiver); Dart has no abstract statics, so they are instance
// methods on the interface — implementability, not call shape,
// is the contract. [Pick.run] validates the `u8` range and
// throws [ArgumentError] outside it: the reference type system
// makes out-of-range payloads unconstructible, and the Dart
// port fails closed instead.

/// The outcome of `insert` and `remove`.
///
/// Because [UpdUnchanged] is an ordinary answer, a caller may
/// `remove` a thread without knowing whether it is currently
/// ready (a running thread is not).
sealed class Upd {
  const Upd._();

  /// The ready set is different afterwards.
  static const changed = UpdChanged();

  /// It was already as asked (inserting a member, removing a non-member).
  static const unchanged = UpdUnchanged();

  /// The thread id is `>= N`; the state is returned exactly as given.
  static const outOfRange = UpdOutOfRange();
}

/// The ready set is different afterwards.
final class UpdChanged extends Upd {
  const UpdChanged() : super._();

  @override
  bool operator ==(Object other) => other is UpdChanged;

  @override
  int get hashCode => 1;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Changed';
}

/// It was already as asked (inserting a member, removing a non-member).
final class UpdUnchanged extends Upd {
  const UpdUnchanged() : super._();

  @override
  bool operator ==(Object other) => other is UpdUnchanged;

  @override
  int get hashCode => 2;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Unchanged';
}

/// The thread id is `>= N`; the state is returned exactly as given.
final class UpdOutOfRange extends Upd {
  const UpdOutOfRange() : super._();

  @override
  bool operator ==(Object other) => other is UpdOutOfRange;

  @override
  int get hashCode => 3;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'OutOfRange';
}

/// The outcome of `dispatch`.
///
/// [PickIdle] is a first-class answer, not an error: an empty
/// ready set must return it, and the safety tier lets a
/// scheduler return it for a non-empty set too (the policy tier
/// does not).
sealed class Pick {
  const Pick._();

  /// No thread was chosen; the state is returned unchanged.
  static const idle = PickIdle();

  /// Thread `id` was ready; it is no longer in the set.
  factory Pick.run(int id) {
    if (id < 0 || id > 255) {
      throw ArgumentError.value(id, 'id', 'must be a u8 (0..255)');
    }
    return PickRun._(id);
  }
}

/// No thread was chosen; the state is returned unchanged.
final class PickIdle extends Pick {
  const PickIdle() : super._();

  @override
  bool operator ==(Object other) => other is PickIdle;

  @override
  int get hashCode => 0;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Idle';
}

/// Thread `id` was ready; it is no longer in the set.
final class PickRun extends Pick {
  const PickRun._(this.id) : super._();

  /// The chosen thread id, in `0..255`.
  final int id;

  @override
  bool operator ==(Object other) => other is PickRun && other.id == id;

  @override
  int get hashCode => id;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Run($id)';
}

/// The scheduler interface. One associated state type, one
/// configuration constant, and one method per operation.
abstract interface class Sched<S> {
  /// The number of thread ids, `0..N`.
  int get n;

  /// The initial state: no thread is ready.
  S init();

  /// Make thread `t` ready. `t >= N` answers [Upd.outOfRange].
  (Upd, S) insert(S state, int t);

  /// Take thread `t` out of the ready set, if it is there.
  /// `t >= N` answers [Upd.outOfRange].
  (Upd, S) remove(S state, int t);

  /// Choose the thread to run next and remove it from the ready
  /// set, or answer [Pick.idle]. Defined for every state; there
  /// is no precondition.
  (Pick, S) dispatch(S state);
}
