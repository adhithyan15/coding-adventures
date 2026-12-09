// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 signature-scheme list decoding: one exact
// RFC 8446 section 4.2.3 length-prefixed vector of two-byte
// `SignatureScheme` identifiers. Unknown identifiers remain data
// for a separate caller-owned policy.

import 'dart:typed_data';

/// The IANA extension type for `signature_algorithms`.
const int signatureAlgorithmsExtensionType = 13;

/// The IANA extension type for `signature_algorithms_cert`.
const int signatureAlgorithmsCertExtensionType = 50;

/// RFC 8446's largest possible number of two-byte scheme identifiers.
const int maxSignatureSchemeCount = 32767;

/// Stable, payload-free framing and resource failures.
sealed class SignatureSchemeListError implements Exception {
  const SignatureSchemeListError();
}

/// The caller supplied a zero or out-of-protocol resource limit.
final class InvalidLimit extends SignatureSchemeListError {
  const InvalidLimit();

  @override
  bool operator ==(Object other) => other is InvalidLimit;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid TLS signature-scheme list limit';
}

/// Extension data omitted the required two-byte vector length.
final class MissingListLength extends SignatureSchemeListError {
  const MissingListLength();

  @override
  bool operator ==(Object other) => other is MissingListLength;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'missing TLS signature-scheme list length';
}

/// The declared vector contained no scheme identifiers.
final class EmptyList extends SignatureSchemeListError {
  const EmptyList();

  @override
  bool operator ==(Object other) => other is EmptyList;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'empty TLS signature-scheme list';
}

/// The declared vector length could not contain complete two-byte values.
final class OddListLength extends SignatureSchemeListError {
  const OddListLength();

  @override
  bool operator ==(Object other) => other is OddListLength;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'odd TLS signature-scheme list length';
}

/// The declared vector length did not consume the complete input.
final class ListLengthMismatch extends SignatureSchemeListError {
  const ListLengthMismatch();

  @override
  bool operator ==(Object other) => other is ListLengthMismatch;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'TLS signature-scheme list length mismatch';
}

/// The declared scheme count exceeded the caller-selected ceiling.
final class TooManySchemes extends SignatureSchemeListError {
  const TooManySchemes();

  @override
  bool operator ==(Object other) => other is TooManySchemes;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'TLS signature-scheme list exceeds the caller limit';
}

/// Caller-selected resource limit for one decoded scheme list.
final class SignatureSchemeListLimits {
  const SignatureSchemeListLimits._(this.maxSchemeCount);

  /// Validate a nonzero ceiling no larger than the RFC vector permits.
  ///
  /// Negative ceilings (unrepresentable as `usize`) join the
  /// zero channel: the reference rejects `0` and over-maximum
  /// with one error, and negatives are neither valid input.
  factory SignatureSchemeListLimits(int maxSchemeCount) {
    if (maxSchemeCount <= 0 || maxSchemeCount > maxSignatureSchemeCount) {
      throw const InvalidLimit();
    }
    return SignatureSchemeListLimits._(maxSchemeCount);
  }

  /// The maximum accepted scheme count.
  final int maxSchemeCount;

  @override
  bool operator ==(Object other) =>
      other is SignatureSchemeListLimits &&
      other.maxSchemeCount == maxSchemeCount;

  @override
  int get hashCode => maxSchemeCount.hashCode;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'SignatureSchemeListLimits { max_scheme_count: $maxSchemeCount }';
}

/// One exact borrowed `SignatureSchemeList` extension-data value.
///
/// Deliberately without value equality (the reference derives
/// neither `Copy`, `Clone`, nor `PartialEq`), keeping later
/// policy attached to the exact decode rather than a
/// reconstructed list.
final class SignatureSchemeList {
  const SignatureSchemeList._({
    required this.extensionData,
    required this.schemeBytes,
  });

  /// The exact complete extension data supplied to the decoder.
  final Uint8List extensionData;

  /// The exact borrowed scheme-identifier bytes.
  final Uint8List schemeBytes;

  /// Return the number of scheme identifiers in preference order.
  int get length => schemeBytes.length ~/ 2;

  /// Return whether the list is empty.
  ///
  /// A successfully decoded list is never empty.
  bool get isEmpty => schemeBytes.isEmpty;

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
    // schemeBytes always holds at least one complete pair, so
    // `length - 2` is non-negative and the comparison is exact.
    if (start < 0 || start > schemeBytes.length - 2) {
      return null;
    }
    return (schemeBytes[start] << 8) | schemeBytes[start + 1];
  }

  /// Iterate over every identifier in wire preference order.
  SignatureSchemeIter iter() => SignatureSchemeIter._(schemeBytes);

  /// Return whether the exact wire identifier occurs in the list.
  bool contains(int scheme) {
    final schemes = iter();
    while (schemes.moveNext()) {
      if (schemes.current == scheme) {
        return true;
      }
    }
    return false;
  }

  /// Byte-exact with the reference's `Debug` impl, including the
  /// non-exhaustive marker: identifiers never render.
  @override
  String toString() => 'SignatureSchemeList { scheme_count: $length, '
      'extension_data: "[OPAQUE]", .. }';
}

/// Exact-size iterator over borrowed two-byte scheme identifiers.
///
/// Fused: [moveNext] stays `false` once exhausted. Each [iter]
/// call returns an independent iterator, mirroring the
/// reference's `Copy` iterator.
final class SignatureSchemeIter implements Iterator<int> {
  SignatureSchemeIter._(Uint8List remaining) : _remaining = remaining;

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
      throw StateError('no current scheme identifier');
    }
    return current;
  }

  /// Byte-exact with the reference's `Debug` impl: remaining
  /// identifiers never render.
  @override
  String toString() => 'SignatureSchemeIter { '
      'remaining_scheme_count: $length, remaining: "[OPAQUE]", .. }';
}

/// Decode one exact RFC 8446 section 4.2.3 `SignatureSchemeList`.
///
/// The caller-selected count ceiling is applied before the result
/// exposes an iterator. Unknown, private-use, and repeated
/// identifiers remain ordered wire data for a later policy layer.
SignatureSchemeList decodeSignatureSchemeList(
  Uint8List extensionData,
  SignatureSchemeListLimits limits,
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
  final schemeBytes = Uint8List.sublistView(extensionData, 2);
  if (schemeBytes.length != declaredLength) {
    throw const ListLengthMismatch();
  }
  if (declaredLength ~/ 2 > limits.maxSchemeCount) {
    throw const TooManySchemes();
  }
  return SignatureSchemeList._(
    extensionData: extensionData,
    schemeBytes: Uint8List.sublistView(extensionData, 2, 2 + declaredLength),
  );
}
