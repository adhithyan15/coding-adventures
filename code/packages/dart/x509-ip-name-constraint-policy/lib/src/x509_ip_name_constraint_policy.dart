// SPDX-License-Identifier: Apache-2.0
//
// Bounded IP-address NameConstraints policy: CIDR range
// validation and presented-address evaluation. DER parsing
// and certificate/path evidence remain separate.

import 'dart:typed_data';

/// Maximum permitted constraints evaluated in one call.
const int maxPermittedIpConstraints = 256;

/// Maximum excluded constraints evaluated in one call.
const int maxExcludedIpConstraints = 256;

/// Maximum presented IP addresses evaluated in one call.
const int maxPresentedIpAddresses = 256;

/// Stable syntax failures for one encoded IP constraint.
sealed class IpConstraintSyntaxError {
  const IpConstraintSyntaxError();

  /// The Rust `{:?}` spelling, for the byte-exact error rendering.
  String get _debug;
}

/// The value was neither 8 octets for IPv4 nor 32 octets for IPv6.
final class ConstraintInvalidLength extends IpConstraintSyntaxError {
  const ConstraintInvalidLength();

  @override
  String get _debug => 'InvalidLength';

  @override
  bool operator ==(Object other) => other is ConstraintInvalidLength;

  @override
  int get hashCode => 0;
}

/// The mask was not a contiguous sequence of one bits followed by zeroes.
final class NonContiguousMask extends IpConstraintSyntaxError {
  const NonContiguousMask();

  @override
  String get _debug => 'NonContiguousMask';

  @override
  bool operator ==(Object other) => other is NonContiguousMask;

  @override
  int get hashCode => 1;
}

/// Stable syntax failures for one presented IP address.
sealed class PresentedIpAddressSyntaxError {
  const PresentedIpAddressSyntaxError();

  /// The Rust `{:?}` spelling, for the byte-exact error rendering.
  String get _debug;
}

/// The value was neither 4 octets for IPv4 nor 16 octets for IPv6.
final class PresentedInvalidLength extends PresentedIpAddressSyntaxError {
  const PresentedInvalidLength();

  @override
  String get _debug => 'InvalidLength';

  @override
  bool operator ==(Object other) => other is PresentedInvalidLength;

  @override
  int get hashCode => 0;
}

/// Stable payload-free evaluation failure categories.
sealed class IpNameConstraintErrorKind {
  const IpNameConstraintErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact error rendering.
  String get _debug;
}

final class TooManyPermittedConstraints extends IpNameConstraintErrorKind {
  const TooManyPermittedConstraints();

  @override
  String get _debug => 'TooManyPermittedConstraints';

  @override
  bool operator ==(Object other) => other is TooManyPermittedConstraints;

  @override
  int get hashCode => 0;
}

final class TooManyExcludedConstraints extends IpNameConstraintErrorKind {
  const TooManyExcludedConstraints();

  @override
  String get _debug => 'TooManyExcludedConstraints';

  @override
  bool operator ==(Object other) => other is TooManyExcludedConstraints;

  @override
  int get hashCode => 1;
}

final class TooManyPresentedAddresses extends IpNameConstraintErrorKind {
  const TooManyPresentedAddresses();

  @override
  String get _debug => 'TooManyPresentedAddresses';

  @override
  bool operator ==(Object other) => other is TooManyPresentedAddresses;

  @override
  int get hashCode => 2;
}

final class InvalidPermittedConstraint extends IpNameConstraintErrorKind {
  const InvalidPermittedConstraint(this.reason);

  final IpConstraintSyntaxError reason;

  @override
  String get _debug => 'InvalidPermittedConstraint(${reason._debug})';

  @override
  bool operator ==(Object other) =>
      other is InvalidPermittedConstraint && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;
}

final class InvalidExcludedConstraint extends IpNameConstraintErrorKind {
  const InvalidExcludedConstraint(this.reason);

  final IpConstraintSyntaxError reason;

  @override
  String get _debug => 'InvalidExcludedConstraint(${reason._debug})';

  @override
  bool operator ==(Object other) =>
      other is InvalidExcludedConstraint && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;
}

final class InvalidPresentedAddress extends IpNameConstraintErrorKind {
  const InvalidPresentedAddress(this.reason);

  final PresentedIpAddressSyntaxError reason;

  @override
  String get _debug => 'InvalidPresentedAddress(${reason._debug})';

  @override
  bool operator ==(Object other) =>
      other is InvalidPresentedAddress && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;
}

final class PresentedAddressExcluded extends IpNameConstraintErrorKind {
  const PresentedAddressExcluded();

  @override
  String get _debug => 'PresentedAddressExcluded';

  @override
  bool operator ==(Object other) => other is PresentedAddressExcluded;

  @override
  int get hashCode => 3;
}

final class PresentedAddressNotPermitted extends IpNameConstraintErrorKind {
  const PresentedAddressNotPermitted();

  @override
  String get _debug => 'PresentedAddressNotPermitted';

  @override
  bool operator ==(Object other) => other is PresentedAddressNotPermitted;

  @override
  int get hashCode => 4;
}

/// One redacted failure and its relevant collection index.
final class IpNameConstraintError implements Exception {
  const IpNameConstraintError(this.kind, this.itemIndex);

  final IpNameConstraintErrorKind kind;
  final int itemIndex;

  @override
  bool operator ==(Object other) =>
      other is IpNameConstraintError &&
      other.kind == kind &&
      other.itemIndex == itemIndex;

  @override
  int get hashCode => Object.hash(kind, itemIndex);

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind and index).
  @override
  String toString() =>
      'X.509 IP name constraint error ${kind._debug} at item $itemIndex';
}

/// Payload-free evidence that every supplied address satisfied the policy.
final class ConstrainedIpAddresses {
  const ConstrainedIpAddresses(this.count);

  final int count;

  /// Return whether the evaluated collection was empty.
  bool get isEmpty => count == 0;

  @override
  bool operator ==(Object other) =>
      other is ConstrainedIpAddresses && other.count == count;

  @override
  int get hashCode => count.hashCode;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'ConstrainedIpAddresses { count: $count }';
}

class _ValidatedConstraint {
  const _ValidatedConstraint(this.address, this.mask);

  final Uint8List address;
  final Uint8List mask;

  bool matches(Uint8List presented) {
    if (presented.length != address.length) {
      return false;
    }
    for (var i = 0; i < presented.length; i++) {
      if (presented[i] & mask[i] != address[i] & mask[i]) {
        return false;
      }
    }
    return true;
  }
}

/// Evaluate presented IP addresses against permitted and excluded subnets.
///
/// Each constraint is the complete RFC 5280 `iPAddress`
/// GeneralName value: address octets followed by an equal-width
/// CIDR mask. Each presented value is only the exact address
/// octets from Subject Alternative Name. All constraints are
/// validated before any presented address is accepted.
ConstrainedIpAddresses evaluateIpNameConstraints(
  List<Uint8List> permittedConstraints,
  List<Uint8List> excludedConstraints,
  List<Uint8List> presentedAddresses,
) {
  _enforceCapacity(
    permittedConstraints.length,
    maxPermittedIpConstraints,
    const TooManyPermittedConstraints(),
  );
  _enforceCapacity(
    excludedConstraints.length,
    maxExcludedIpConstraints,
    const TooManyExcludedConstraints(),
  );
  _enforceCapacity(
    presentedAddresses.length,
    maxPresentedIpAddresses,
    const TooManyPresentedAddresses(),
  );

  final permitted = <_ValidatedConstraint>[];
  for (var index = 0; index < permittedConstraints.length; index++) {
    try {
      permitted.add(_validateConstraint(permittedConstraints[index]));
    } on IpConstraintSyntaxError catch (reason) {
      throw IpNameConstraintError(
        InvalidPermittedConstraint(reason),
        index,
      );
    }
  }

  final excluded = <_ValidatedConstraint>[];
  for (var index = 0; index < excludedConstraints.length; index++) {
    try {
      excluded.add(_validateConstraint(excludedConstraints[index]));
    } on IpConstraintSyntaxError catch (reason) {
      throw IpNameConstraintError(
        InvalidExcludedConstraint(reason),
        index,
      );
    }
  }

  for (var index = 0; index < presentedAddresses.length; index++) {
    final presented = presentedAddresses[index];
    try {
      _validatePresentedAddress(presented);
    } on PresentedIpAddressSyntaxError catch (reason) {
      throw IpNameConstraintError(
        InvalidPresentedAddress(reason),
        index,
      );
    }

    if (excluded.any((constraint) => constraint.matches(presented))) {
      throw IpNameConstraintError(
        const PresentedAddressExcluded(),
        index,
      );
    }

    if (permittedConstraints.isNotEmpty &&
        !permitted.any((constraint) => constraint.matches(presented))) {
      throw IpNameConstraintError(
        const PresentedAddressNotPermitted(),
        index,
      );
    }
  }

  return ConstrainedIpAddresses(presentedAddresses.length);
}

void _enforceCapacity(int actual, int maximum, IpNameConstraintErrorKind kind) {
  if (actual > maximum) {
    throw IpNameConstraintError(kind, maximum);
  }
}

_ValidatedConstraint _validateConstraint(Uint8List value) {
  final int addressLength;
  switch (value.length) {
    case 8:
      addressLength = 4;
    case 32:
      addressLength = 16;
    default:
      throw const ConstraintInvalidLength();
  }
  final address = Uint8List.sublistView(value, 0, addressLength);
  final mask = Uint8List.sublistView(value, addressLength);
  if (!_isContiguousMask(mask)) {
    throw const NonContiguousMask();
  }
  return _ValidatedConstraint(address, mask);
}

void _validatePresentedAddress(Uint8List value) {
  switch (value.length) {
    case 4:
    case 16:
      break;
    default:
      throw const PresentedInvalidLength();
  }
}

bool _isContiguousMask(Uint8List mask) {
  var sawZero = false;
  for (final octet in mask) {
    for (var bit = 7; bit >= 0; bit--) {
      final isOne = octet & (1 << bit) != 0;
      if (sawZero && isOne) {
        return false;
      }
      sawZero = sawZero || !isOne;
    }
  }
  return true;
}
