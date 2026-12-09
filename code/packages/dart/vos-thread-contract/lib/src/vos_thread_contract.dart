library;

// SPDX-License-Identifier: Apache-2.0
//
// The reduced thread-table interface (VOS-C02c, VOS12): the
// descriptors, replies, run targets, plus the [ThreadTable]
// interface that implementations satisfy. It contains no
// thread-table implementation. The first instance fixes `T = 2`;
// it covers all eight priority/tag configs, every byte task id,
// and the full `NoSlot | Slot(u8)` run input.
//
// Each operation is deterministic, by-value, and total over
// invariant states and its complete input domain. Errors are
// enum values and preserve the complete state.
//
// Fidelity notes: the reference trait methods are static (no
// receiver); Dart has no abstract statics, so they are instance
// methods on the interface — implementability, not call shape,
// is the contract. Payload factories ([Reply.created],
// [RunTarget.slot]) validate the `u8` range and throw
// [ArgumentError] outside it: the reference type system makes
// out-of-range payloads unconstructible, and the Dart port fails
// closed instead.

/// The priority and partition descriptors supplied to initialization.
final class Config {
  const Config({required this.high0, required this.tag0, required this.tag1});

  /// Selects the identity or swapped mapping from task id to rank.
  final bool high0;

  /// Static partition tag for task slot 0.
  final bool tag0;

  /// Static partition tag for task slot 1.
  final bool tag1;

  @override
  bool operator ==(Object other) =>
      other is Config &&
      other.high0 == high0 &&
      other.tag0 == tag0 &&
      other.tag1 == tag1;

  @override
  int get hashCode => Object.hash(high0, tag0, tag1);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Config { high0: $high0, tag0: $tag0, tag1: $tag1 }';
}

/// A total response for a thread-table operation.
sealed class Reply {
  const Reply._();

  /// The caller supplied a free in-range slot and it became runnable.
  factory Reply.created(int id) {
    if (id < 0 || id > 255) {
      throw ArgumentError.value(id, 'id', 'must be a u8 (0..255)');
    }
    return ReplyCreated._(id);
  }

  /// A lifecycle transition changed the table.
  static const changed = ReplyChanged();

  /// The requested operation already held or selected the requested state.
  static const unchanged = ReplyUnchanged();

  /// A task id is outside the fixed range `0..T`.
  static const outOfRange = ReplyOutOfRange();

  /// The task's lifecycle state does not admit the requested transition.
  static const invalidTransition = ReplyInvalidTransition();
}

/// The caller supplied a free in-range slot and it became runnable.
final class ReplyCreated extends Reply {
  const ReplyCreated._(this.id) : super._();

  /// The created task id, in `0..255`.
  final int id;

  @override
  bool operator ==(Object other) => other is ReplyCreated && other.id == id;

  @override
  int get hashCode => id;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Created($id)';
}

/// A lifecycle transition changed the table.
final class ReplyChanged extends Reply {
  const ReplyChanged() : super._();

  @override
  bool operator ==(Object other) => other is ReplyChanged;

  @override
  int get hashCode => 1;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Changed';
}

/// The requested operation already held or selected the requested state.
final class ReplyUnchanged extends Reply {
  const ReplyUnchanged() : super._();

  @override
  bool operator ==(Object other) => other is ReplyUnchanged;

  @override
  int get hashCode => 2;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Unchanged';
}

/// A task id is outside the fixed range `0..T`.
final class ReplyOutOfRange extends Reply {
  const ReplyOutOfRange() : super._();

  @override
  bool operator ==(Object other) => other is ReplyOutOfRange;

  @override
  int get hashCode => 3;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'OutOfRange';
}

/// The task's lifecycle state does not admit the requested transition.
final class ReplyInvalidTransition extends Reply {
  const ReplyInvalidTransition() : super._();

  @override
  bool operator ==(Object other) => other is ReplyInvalidTransition;

  @override
  int get hashCode => 4;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'InvalidTransition';
}

/// The scheduler's decision for the currently running task.
sealed class RunTarget {
  const RunTarget._();

  /// No ordinary task is selected; the kernel or idle context runs elsewhere.
  static const noSlot = RunNoSlot();

  /// Select a task id. Values `2..=255` are defined out-of-range inputs.
  factory RunTarget.slot(int id) {
    if (id < 0 || id > 255) {
      throw ArgumentError.value(id, 'id', 'must be a u8 (0..255)');
    }
    return RunSlot._(id);
  }
}

/// No ordinary task is selected; the kernel or idle context runs elsewhere.
final class RunNoSlot extends RunTarget {
  const RunNoSlot() : super._();

  @override
  bool operator ==(Object other) => other is RunNoSlot;

  @override
  int get hashCode => 0;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'NoSlot';
}

/// Select a task id. Values `2..=255` are defined out-of-range inputs.
final class RunSlot extends RunTarget {
  const RunSlot._(this.id) : super._();

  /// The selected task id, in `0..255`.
  final int id;

  @override
  bool operator ==(Object other) => other is RunSlot && other.id == id;

  @override
  int get hashCode => id;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Slot($id)';
}

/// Reduced thread-table interface. `State` belongs to one
/// kernel-record field.
abstract interface class ThreadTable<S> {
  /// Fixed table shape for this contract instance; the contract pins it to 2.
  int get t;

  /// Initialize the two ordinary task slots and preserve the descriptors.
  S init(Config config);

  /// Create the caller-selected free slot as a runnable task.
  (Reply, S) create(S state, int id);

  /// Remove a live task slot, including a running one.
  (Reply, S) exit(S state, int id);

  /// Block a runnable or running task.
  (Reply, S) block(S state, int id);

  /// Make a blocked task runnable.
  (Reply, S) unblock(S state, int id);

  /// Apply the scheduler's selected task or `NoSlot` decision.
  (Reply, S) run(S state, RunTarget target);
}
