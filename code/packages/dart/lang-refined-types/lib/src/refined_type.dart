/// RefinedType — the unified type representation.
///
/// The Dart lane of the reference `lib` module's `RefinedType`.
library;

import 'kind.dart';
import 'predicate.dart';

/// A LANG23 refined type: a base [Kind] plus an optional [Predicate].
///
/// When [predicate] is null, the type is *unrefined* and behaves exactly
/// as the corresponding LANG22 Tier A type hint string.
class RefinedType {
  /// Construct an unrefined type with the given kind.
  RefinedType.unrefined(this.kind) : predicate = null;

  /// Construct a refined type.
  RefinedType.refined(this.kind, this.predicate);

  /// The base kind (i64, f64, bool, class-id, "any").
  final Kind kind;

  /// Optional predicate restricting the value set within [kind].
  /// Null means "any value of [kind]" — unchanged from LANG22.
  final Predicate? predicate;

  /// Return `true` if this type carries no refinement predicate.
  bool isUnrefined() => predicate == null;

  /// Return `true` if this type carries a refinement predicate.
  bool isRefined() => predicate != null;

  /// A human-readable summary of the type.
  ///
  /// ```text
  /// i64               (unrefined)
  /// i64 where (x ∈ [0, 128))  (refined)
  /// ```
  String displayStr() {
    final p = predicate;
    if (p == null) {
      return kind.toString();
    }
    return '$kind where $p';
  }

  @override
  bool operator ==(Object other) =>
      other is RefinedType &&
      other.kind == kind &&
      other.predicate == predicate;

  @override
  int get hashCode => Object.hash(kind, predicate);

  @override
  String toString() => displayStr();
}
