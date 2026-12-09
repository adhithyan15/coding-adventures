// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 client cipher-suite offer framing and
// selection binding.
//
// [ClientCipherSuiteOffer] preserves a caller-owned
// preference-ordered list of exact two-byte wire
// identifiers, including explicitly configured unknown
// values used by reserved-value or GREASE policy.
// Construction bounds the list, rejects duplicates, and
// proves that at least one entry is authorized by a
// repository-owned [CipherSuitePolicy].

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';

/// Reviewed ceiling for entries retained by one client offer.
///
/// The TLS wire vector can represent more entries, but this
/// package narrows the caller-controlled work bound to keep
/// duplicate checks small and predictable.
const int maxClientCipherSuiteOfferCount = 64;

/// Largest encoded offer produced by this package, including
/// the length field.
const int maxEncodedClientCipherSuiteOfferLength =
    2 + maxClientCipherSuiteOfferCount * 2;

/// Stable failures that retain no offered or selected wire
/// identifiers.
///
/// The rendering carries the reference `Display` text (Dart
/// has a single rendering channel).
sealed class CipherSuiteOfferError implements Exception {
  const CipherSuiteOfferError();
}

/// The caller supplied no cipher-suite identifiers.
final class EmptyOffer extends CipherSuiteOfferError {
  const EmptyOffer();

  @override
  bool operator ==(Object other) => other is EmptyOffer;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'empty TLS cipher-suite offer';
}

/// The caller exceeded the reviewed entry-count ceiling.
final class TooManyCipherSuites extends CipherSuiteOfferError {
  const TooManyCipherSuites();

  @override
  bool operator ==(Object other) => other is TooManyCipherSuites;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'TLS cipher-suite offer exceeds the entry limit';
}

/// The same exact wire identifier appeared more than once.
final class DuplicateOfferCipherSuite extends CipherSuiteOfferError {
  const DuplicateOfferCipherSuite();

  @override
  bool operator ==(Object other) => other is DuplicateOfferCipherSuite;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'duplicate TLS cipher suite in client offer';
}

/// No offered identifier was authorized by the supplied suite policy.
final class NoPolicyAuthorizedCipherSuite extends CipherSuiteOfferError {
  const NoPolicyAuthorizedCipherSuite();

  @override
  bool operator ==(Object other) => other is NoPolicyAuthorizedCipherSuite;

  @override
  int get hashCode => 3;

  @override
  String toString() =>
      'TLS cipher-suite offer contains no policy-authorized suite';
}

/// Caller-owned output could not hold the complete encoded offer.
final class OfferOutputTooSmall extends CipherSuiteOfferError {
  const OfferOutputTooSmall();

  @override
  bool operator ==(Object other) => other is OfferOutputTooSmall;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'output is too small for the TLS cipher-suite offer';
}

/// The server selected an identifier absent from the original offer.
final class UnofferedServerSelection extends CipherSuiteOfferError {
  const UnofferedServerSelection();

  @override
  bool operator ==(Object other) => other is UnofferedServerSelection;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'server selected an unoffered TLS cipher suite';
}

/// The offered server selection was rejected by the suite policy.
final class PolicyRejectedServerSelection extends CipherSuiteOfferError {
  const PolicyRejectedServerSelection(this.error);

  /// The wrapped policy failure (never rendered).
  final PolicyError error;

  @override
  bool operator ==(Object other) =>
      other is PolicyRejectedServerSelection && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() =>
      'server-selected TLS cipher suite was rejected by policy';
}

/// One validated borrowed client cipher-suite preference list.
///
/// Wire identifiers are validated values: the constructor
/// pins a copy, since later caller mutation must not
/// invalidate the duplicate and authorization proofs. Unknown
/// entries are retained in order, while the copied policy
/// proves that at least one entry is usable and later binds a
/// server selection to the same authorization.
final class ClientCipherSuiteOffer {
  const ClientCipherSuiteOffer._(this._wireIds, this._policy);

  /// Validate one bounded, duplicate-free offer against a suite
  /// policy. Identifiers outside `0..65535` are unrepresentable
  /// as the reference `u16` wire values; they throw
  /// [ArgumentError] at first use rather than masking, since
  /// masking a protocol identifier could authorize the wrong
  /// suite.
  factory ClientCipherSuiteOffer(
    List<int> wireIds,
    CipherSuitePolicy policy,
  ) {
    if (wireIds.isEmpty) {
      throw const EmptyOffer();
    }
    if (wireIds.length > maxClientCipherSuiteOfferCount) {
      throw const TooManyCipherSuites();
    }

    var hasAuthorizedSuite = false;
    for (var index = 0; index < wireIds.length; index++) {
      final wireId = wireIds[index];
      if (wireId < 0 || wireId > 0xffff) {
        throw ArgumentError.value(
          wireId,
          'wireIds[$index]',
          'must fit in 16 bits',
        );
      }
      if (wireIds.sublist(0, index).contains(wireId)) {
        throw const DuplicateOfferCipherSuite();
      }
      hasAuthorizedSuite |= _selectOk(policy, wireId);
    }
    if (!hasAuthorizedSuite) {
      throw const NoPolicyAuthorizedCipherSuite();
    }

    return ClientCipherSuiteOffer._(List.of(wireIds), policy);
  }

  final List<int> _wireIds;
  final CipherSuitePolicy _policy;

  /// Return the number of retained preference entries.
  int get length => _wireIds.length;

  /// Return whether the offer is empty.
  ///
  /// Validated offers are never empty.
  bool get isEmpty => _wireIds.isEmpty;

  /// Return the exact identifier at one preference index, or
  /// null when out of range.
  int? get(int index) =>
      index < 0 || index >= _wireIds.length ? null : _wireIds[index];

  /// Return whether one exact identifier was offered.
  bool contains(int wireId) => _wireIds.contains(wireId);

  /// Return the complete encoded vector length, including its
  /// two-byte prefix.
  int get encodedLength => 2 + _wireIds.length * 2;

  /// Encode the complete ClientHello cipher-suite vector.
  ///
  /// Capacity is validated before any output byte changes, so
  /// failure is atomic. Bytes after the returned length are
  /// not modified. Returns the encoded length.
  int encode(Uint8List output) {
    final encodedLength = this.encodedLength;
    if (output.length < encodedLength) {
      throw const OfferOutputTooSmall();
    }

    final vectorLength = _wireIds.length * 2;
    output[0] = (vectorLength >> 8) & 0xff;
    output[1] = vectorLength & 0xff;
    for (var i = 0; i < _wireIds.length; i++) {
      output[2 + 2 * i] = (_wireIds[i] >> 8) & 0xff;
      output[2 + 2 * i + 1] = _wireIds[i] & 0xff;
    }
    return encodedLength;
  }

  /// Bind one server-selected identifier to this offer and its
  /// policy. Identifiers outside `u16` simply miss the offer
  /// and fail closed as unoffered.
  SelectedCipherSuite validateServerSelection(int wireId) {
    if (!contains(wireId)) {
      throw const UnofferedServerSelection();
    }
    try {
      return _policy.select(wireId);
    } on PolicyError catch (error) {
      throw PolicyRejectedServerSelection(error);
    }
  }

  @override
  String toString() =>
      'ClientCipherSuiteOffer { cipher_suite_count: ${_wireIds.length}, '
      'wire_ids: "[OPAQUE POLICY DATA]", .. }';

  @override
  bool operator ==(Object other) =>
      other is ClientCipherSuiteOffer &&
      _wireIdsEqual(other._wireIds, _wireIds) &&
      other._policy == _policy;

  @override
  int get hashCode => Object.hash(Object.hashAll(_wireIds), _policy);
}

bool _wireIdsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

bool _selectOk(CipherSuitePolicy policy, int wireId) {
  try {
    policy.select(wireId);
    return true;
  } on PolicyError {
    return false;
  }
}
