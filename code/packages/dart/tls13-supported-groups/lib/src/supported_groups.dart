// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 `supported_groups` extension-data decoding: one
// exact RFC 8446 section 4.2.7 length-prefixed vector of two-byte
// `NamedGroup` identifiers. Unknown identifiers remain data for a
// separate caller-owned policy.

import 'dart:typed_data';

/// The IANA extension type for `supported_groups`.
const int supportedGroupsExtensionType = 10;

/// RFC 8446's largest possible number of two-byte group identifiers.
const int maxNamedGroupCount = 32767;

/// Stable, payload-free framing and resource failures.
sealed class NamedGroupListError implements Exception {
  const NamedGroupListError();
}

/// The caller supplied a zero or out-of-protocol resource limit.
final class InvalidLimit extends NamedGroupListError {
  const InvalidLimit();

  @override
  bool operator ==(Object other) => other is InvalidLimit;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid TLS named-group list limit';
}

/// Extension data omitted the required two-byte vector length.
final class MissingListLength extends NamedGroupListError {
  const MissingListLength();

  @override
  bool operator ==(Object other) => other is MissingListLength;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'missing TLS named-group list length';
}

/// The declared vector contained no group identifiers.
final class EmptyList extends NamedGroupListError {
  const EmptyList();

  @override
  bool operator ==(Object other) => other is EmptyList;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'empty TLS named-group list';
}

/// The declared vector length could not contain complete two-byte values.
final class OddListLength extends NamedGroupListError {
  const OddListLength();

  @override
  bool operator ==(Object other) => other is OddListLength;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'odd TLS named-group list length';
}

/// The declared vector length did not consume the complete input.
final class ListLengthMismatch extends NamedGroupListError {
  const ListLengthMismatch();

  @override
  bool operator ==(Object other) => other is ListLengthMismatch;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'TLS named-group list length mismatch';
}

/// The declared group count exceeded the caller-selected ceiling.
final class TooManyGroups extends NamedGroupListError {
  const TooManyGroups();

  @override
  bool operator ==(Object other) => other is TooManyGroups;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'TLS named-group list exceeds the caller limit';
}

/// Caller-selected resource limit for one decoded named-group list.
final class NamedGroupListLimits {
  const NamedGroupListLimits._(this.maxGroupCount);

  /// Validate a nonzero ceiling no larger than the RFC vector permits.
  ///
  /// Negative ceilings (unrepresentable as `usize`) join the
  /// zero channel: the reference rejects `0` and over-maximum
  /// with one error, and negatives are neither valid input.
  factory NamedGroupListLimits(int maxGroupCount) {
    if (maxGroupCount <= 0 || maxGroupCount > maxNamedGroupCount) {
      throw const InvalidLimit();
    }
    return NamedGroupListLimits._(maxGroupCount);
  }

  /// The maximum accepted group count.
  final int maxGroupCount;

  @override
  bool operator ==(Object other) =>
      other is NamedGroupListLimits && other.maxGroupCount == maxGroupCount;

  @override
  int get hashCode => maxGroupCount.hashCode;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'NamedGroupListLimits { max_group_count: $maxGroupCount }';
}

/// One exact borrowed RFC 8446 `NamedGroupList` extension-data value.
///
/// Deliberately without value equality (the reference derives
/// neither `Copy`, `Clone`, nor `PartialEq`), keeping later
/// policy attached to the exact decode rather than a
/// reconstructed list.
final class NamedGroupList {
  const NamedGroupList._({
    required this.extensionData,
    required this.groupBytes,
  });

  /// The exact complete extension data supplied to the decoder.
  final Uint8List extensionData;

  /// The exact borrowed group-identifier bytes.
  final Uint8List groupBytes;

  /// Return the number of group identifiers in preference order.
  int get length => groupBytes.length ~/ 2;

  /// Return whether the list is empty.
  ///
  /// A successfully decoded list is never empty.
  bool get isEmpty => groupBytes.isEmpty;

  /// Return the identifier at one preference index, or `null`
  /// when the index selects no complete two-byte value.
  ///
  /// Negative indices miss (the reference's `usize` cannot
  /// represent them, and its checked index arithmetic maps every
  /// domain failure to `None` rather than panicking). Products
  /// that overflow Dart's 64-bit integers wrap negative and miss
  /// the same way the reference's `checked_mul` misses. The end
  /// comparison subtracts from the length instead of adding to
  /// the start, so the check itself cannot wrap: `start + 2`
  /// would overflow for `start == 2^63 - 2`.
  int? get(int index) {
    if (index < 0) {
      return null;
    }
    final start = index * 2;
    // groupBytes always holds at least one complete pair, so
    // `length - 2` is non-negative and the comparison is exact.
    if (start < 0 || start > groupBytes.length - 2) {
      return null;
    }
    return (groupBytes[start] << 8) | groupBytes[start + 1];
  }

  /// Iterate over every identifier in wire preference order.
  NamedGroupIter iter() => NamedGroupIter._(groupBytes);

  /// Return whether the exact wire identifier occurs in the list.
  bool contains(int group) {
    final groups = iter();
    while (groups.moveNext()) {
      if (groups.current == group) {
        return true;
      }
    }
    return false;
  }

  /// Byte-exact with the reference's `Debug` impl, including the
  /// non-exhaustive marker: identifiers never render.
  @override
  String toString() => 'NamedGroupList { group_count: $length, '
      'extension_data: "[OPAQUE]", .. }';
}

/// Exact-size iterator over borrowed two-byte group identifiers.
///
/// Fused: [moveNext] stays `false` once exhausted. Each [iter]
/// call returns an independent iterator, mirroring the
/// reference's `Copy` iterator.
final class NamedGroupIter implements Iterator<int> {
  NamedGroupIter._(Uint8List remaining) : _remaining = remaining;

  Uint8List _remaining;
  int? _current;

  /// Return the number of identifiers not yet yielded.
  int get length => _remaining.length ~/ 2;

  @override
  bool moveNext() {
    if (_remaining.length < 2) {
      _current = null;
      return false;
    }
    _current = (_remaining[0] << 8) | _remaining[1];
    _remaining = Uint8List.sublistView(_remaining, 2);
    return true;
  }

  /// The most recently yielded identifier.
  ///
  /// Throws [StateError] before the first [moveNext] or after
  /// exhaustion, per the Dart iterator contract (the reference
  /// expresses this state as `None` from `next()`).
  @override
  int get current {
    final current = _current;
    if (current == null) {
      throw StateError('no current group identifier');
    }
    return current;
  }

  /// Byte-exact with the reference's `Debug` impl: remaining
  /// identifiers never render.
  @override
  String toString() => 'NamedGroupIter { '
      'remaining_group_count: $length, remaining: "[OPAQUE]", .. }';
}

/// Decode one exact RFC 8446 section 4.2.7 `NamedGroupList`.
///
/// The caller-selected count ceiling is applied before the result
/// exposes an iterator. Unknown, private-use, and repeated
/// identifiers remain ordered wire data for a later policy layer.
NamedGroupList decodeSupportedGroups(
  Uint8List extensionData,
  NamedGroupListLimits limits,
) {
  if (extensionData.length < 2) {
    throw const MissingListLength();
  }
  final declaredLength = (extensionData[0] << 8) | extensionData[1];
  if (declaredLength == 0) {
    throw const EmptyList();
  }
  if (declaredLength.isOdd) {
    throw const OddListLength();
  }
  final groupBytes = Uint8List.sublistView(extensionData, 2);
  if (groupBytes.length != declaredLength) {
    throw const ListLengthMismatch();
  }
  if (declaredLength ~/ 2 > limits.maxGroupCount) {
    throw const TooManyGroups();
  }
  return NamedGroupList._(
    extensionData: extensionData,
    groupBytes: Uint8List.sublistView(extensionData, 2, 2 + declaredLength),
  );
}
