// SPDX-License-Identifier: Apache-2.0
//
// Bounded RFC 5280 Subject Alternative Name values: one
// extension's DNS and IP identities for a separate identity
// matcher. This library grants no certificate-path, trust-root,
// or TLS authority.

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart'
    show DerErrorKind, DerTag, TagClass;
import 'package:coding_adventures_x509_extension/x509_extension.dart';

/// RFC 5280 `id-ce-subjectAltName` (`2.5.29.17`).
const List<int> subjectAltNameOid = [2, 5, 29, 17];

/// Maximum number of GeneralName values accepted from one extension.
const int maxGeneralNames = 256;

/// Capitalize the first letter: every Dart `Asn1ErrorKind` /
/// `DerErrorKind` name is the Rust `{:?}` variant with a lowercase
/// initial (`unexpectedTag` vs `UnexpectedTag`), verified against
/// both enums.
String _rustVariant(String dartName) =>
    dartName[0].toUpperCase() + dartName.substring(1);

/// The Rust `{:?}` of an ASN.1 kind (with the framing payload).
String _asn1Debug(Asn1ErrorKind kind, DerErrorKind? framingKind) {
  final inner = _rustVariant(kind.name);
  if (kind != Asn1ErrorKind.framing || framingKind == null) {
    return inner;
  }
  return '$inner(${_rustVariant(framingKind.name)})';
}

/// Stable failure categories. No category retains source bytes or names.
sealed class SubjectAltNameErrorKind {
  const SubjectAltNameErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [SubjectAltNameError] rendering.
  String get _debug;
}

final class WrongExtensionId extends SubjectAltNameErrorKind {
  const WrongExtensionId();

  @override
  String get _debug => 'WrongExtensionId';

  @override
  bool operator ==(Object other) => other is WrongExtensionId;

  @override
  int get hashCode => 0;
}

final class SanStructure extends SubjectAltNameErrorKind {
  const SanStructure(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'Structure(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is SanStructure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class SanEmpty extends SubjectAltNameErrorKind {
  const SanEmpty();

  @override
  String get _debug => 'Empty';

  @override
  bool operator ==(Object other) => other is SanEmpty;

  @override
  int get hashCode => 1;
}

final class TooManyNames extends SubjectAltNameErrorKind {
  const TooManyNames();

  @override
  String get _debug => 'TooManyNames';

  @override
  bool operator ==(Object other) => other is TooManyNames;

  @override
  int get hashCode => 2;
}

final class InvalidGeneralNameTag extends SubjectAltNameErrorKind {
  const InvalidGeneralNameTag();

  @override
  String get _debug => 'InvalidGeneralNameTag';

  @override
  bool operator ==(Object other) => other is InvalidGeneralNameTag;

  @override
  int get hashCode => 3;
}

final class EmptyGeneralName extends SubjectAltNameErrorKind {
  const EmptyGeneralName();

  @override
  String get _debug => 'EmptyGeneralName';

  @override
  bool operator ==(Object other) => other is EmptyGeneralName;

  @override
  int get hashCode => 4;
}

final class InvalidIa5Name extends SubjectAltNameErrorKind {
  const InvalidIa5Name(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidIa5Name(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidIa5Name &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class InvalidIpAddressLength extends SubjectAltNameErrorKind {
  const InvalidIpAddressLength();

  @override
  String get _debug => 'InvalidIpAddressLength';

  @override
  bool operator ==(Object other) => other is InvalidIpAddressLength;

  @override
  int get hashCode => 5;
}

final class InvalidRegisteredId extends SubjectAltNameErrorKind {
  const InvalidRegisteredId(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidRegisteredId(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidRegisteredId &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

/// A redacted failure at an offset local to the encapsulated value.
final class SubjectAltNameError implements Exception {
  const SubjectAltNameError(this.kind, this.offset);

  final SubjectAltNameErrorKind kind;
  final int offset;

  static SubjectAltNameError _structure(Asn1Exception error) =>
      SubjectAltNameError(
        SanStructure(error.kind, error.framingKind),
        error.offset,
      );

  static SubjectAltNameError _childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final base =
        error.kind == Asn1ErrorKind.framing ? valueOffset : childOffset;
    return SubjectAltNameError(
      SanStructure(error.kind, error.framingKind),
      base + error.offset,
    );
  }

  static SubjectAltNameError _ia5(Asn1Exception error, int childOffset) =>
      SubjectAltNameError(
        InvalidIa5Name(error.kind, error.framingKind),
        childOffset + error.offset,
      );

  static SubjectAltNameError _registeredId(
    Asn1Exception error,
    int childOffset,
  ) =>
      SubjectAltNameError(
        InvalidRegisteredId(error.kind, error.framingKind),
        childOffset + error.offset,
      );

  @override
  bool operator ==(Object other) =>
      other is SubjectAltNameError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind and offset).
  @override
  String toString() =>
      'X.509 subject alternative name error ${kind._debug} at byte $offset';
}

/// One validated IP identity: 4 (v4) or 16 (v6) network-order octets.
///
/// The reference hands callers `std::net::IpAddr`; this lane
/// carries the same octets without a socket type, since nothing
/// here opens connections.
final class X509IpAddress {
  X509IpAddress._(Uint8List octets) : _octets = Uint8List.fromList(octets);

  final Uint8List _octets;

  /// The 4 (v4) or 16 (v6) network-order octets.
  Uint8List get octets => Uint8List.fromList(_octets);

  /// Whether this identity is an IPv4 address.
  bool get isV4 => _octets.length == 4;

  /// Whether this identity is an IPv6 address.
  bool get isV6 => _octets.length == 16;

  @override
  bool operator ==(Object other) =>
      other is X509IpAddress && _bytesEqual(other._octets, _octets);

  @override
  int get hashCode => Object.hashAll(_octets);

  // No toString: addresses render as counts in the redacted
  // value diagnostic by design; octets are available above.
}

/// One bounded collection of identities decoded from Subject Alternative Name.
final class SubjectAlternativeName {
  SubjectAlternativeName._({
    required List<String> dnsNames,
    required List<X509IpAddress> ipAddresses,
    required this.totalNames,
  })  : _dnsNames = List.unmodifiable(dnsNames),
        _ipAddresses = List.unmodifiable(ipAddresses);

  final List<String> _dnsNames;
  final List<X509IpAddress> _ipAddresses;
  final int totalNames;

  /// Decoded DNS-ID values in wire order relative to other DNS-IDs.
  List<String> get dnsNames => _dnsNames;

  /// Decoded IP-ID values in wire order relative to other IP-IDs.
  List<X509IpAddress> get ipAddresses => _ipAddresses;

  int get length => totalNames;

  bool get isEmpty => totalNames == 0;

  /// Number of validated primitive or bounded constructed choices
  /// not retained as DNS or IP identities.
  int get opaqueNames => totalNames - _dnsNames.length - _ipAddresses.length;

  /// Byte-exact with the reference's redacted `Debug`: counts
  /// only, never names or addresses.
  @override
  String toString() =>
      'SubjectAlternativeName { dns_names: ${_dnsNames.length}, '
      'ip_addresses: ${_ipAddresses.length}, opaque_names: $opaqueNames }';
}

/// Decode one generic extension as RFC 5280 Subject Alternative Name.
SubjectAlternativeName decodeSubjectAltName(
  Asn1Decoder decoder,
  X509ExtensionValue extension,
) {
  if (!_isSubjectAltNameOid(extension.extensionId)) {
    throw const SubjectAltNameError(WrongExtensionId(), 0);
  }

  late final Asn1Element root;
  try {
    root = decoder.decodeExact(extension.extensionValue);
  } on Asn1Exception catch (error) {
    throw SubjectAltNameError._structure(error);
  }
  final valueOffset = root.header.length;
  final valueLength = root.value.length;
  late final Asn1Cursor names;
  try {
    names = decoder.sequence(root);
  } on Asn1Exception catch (error) {
    throw SubjectAltNameError._structure(error);
  }
  final dnsNames = <String>[];
  final ipAddresses = <X509IpAddress>[];
  var totalNames = 0;

  while (names.remaining.isNotEmpty) {
    final childOffset =
        _childOffset(valueOffset, valueLength, names.remaining.length);
    late final Asn1Element element;
    try {
      // A non-empty DER cursor always yields one element (its
      // `read` returns null only on empty input, and malformed
      // input throws instead), mirroring the reference's
      // `.expect("a non-empty DER cursor must yield one element")`.
      element = names.read(decoder)!;
    } on Asn1Exception catch (error) {
      throw SubjectAltNameError._childStructure(
          error, valueOffset, childOffset);
    }

    if (totalNames == maxGeneralNames) {
      throw SubjectAltNameError(const TooManyNames(), childOffset);
    }

    _validateGeneralNameTag(element.tag, childOffset);
    if (element.value.isEmpty) {
      throw SubjectAltNameError(
        const EmptyGeneralName(),
        childOffset + element.header.length,
      );
    }

    switch (element.tag.number) {
      case 1:
      case 6:
        try {
          decodeImplicitIA5String(element, element.tag.number);
        } on Asn1Exception catch (error) {
          throw SubjectAltNameError._ia5(error, childOffset);
        }
      case 2:
        try {
          dnsNames.add(decodeImplicitIA5String(element, 2));
        } on Asn1Exception catch (error) {
          throw SubjectAltNameError._ia5(error, childOffset);
        }
      case 7:
        // No catch: the tag was already validated as primitive
        // context 7 above, and octet-string decoding performs no
        // further checks — this call is infallible here, in the
        // Rust reference either.
        final octets = decodeImplicitOctetString(element, 7);
        if (octets.length != 4 && octets.length != 16) {
          throw SubjectAltNameError(
            const InvalidIpAddressLength(),
            childOffset + element.header.length,
          );
        }
        ipAddresses.add(X509IpAddress._(octets));
      case 8:
        try {
          decodeImplicitObjectIdentifier(element, 8, decoder.limits);
        } on Asn1Exception catch (error) {
          throw SubjectAltNameError._registeredId(error, childOffset);
        }
      default:
        // Tags 0, 3, 4, and 5: validated opaque choices, counted
        // but not retained. Every other number was already
        // rejected by [_validateGeneralNameTag], so this arm is
        // taken only by those four.
        break;
    }
    totalNames += 1;
  }

  if (totalNames == 0) {
    throw SubjectAltNameError(const SanEmpty(), valueOffset);
  }
  // The loop only exits on empty remaining input, so `finish`
  // cannot fail here — in the Rust reference either.
  names.finish();
  return SubjectAlternativeName._(
    dnsNames: dnsNames,
    ipAddresses: ipAddresses,
    totalNames: totalNames,
  );
}

void _validateGeneralNameTag(DerTag tag, int offset) {
  final bool expectedConstructed;
  switch (tag.number) {
    case 0:
    case 3:
    case 4:
    case 5:
      expectedConstructed = true;
    case 1:
    case 2:
    case 6:
    case 7:
    case 8:
      expectedConstructed = false;
    default:
      throw SubjectAltNameError(const InvalidGeneralNameTag(), offset);
  }
  if (tag.tagClass != TagClass.contextSpecific ||
      tag.constructed != expectedConstructed) {
    throw SubjectAltNameError(const InvalidGeneralNameTag(), offset);
  }
}

bool _isSubjectAltNameOid(X509ExtensionIdentifier id) {
  if (id.arcs.length != subjectAltNameOid.length) {
    return false;
  }
  for (var i = 0; i < subjectAltNameOid.length; i++) {
    if (id.arcs[i] != BigInt.from(subjectAltNameOid[i])) {
      return false;
    }
  }
  return true;
}

bool _bytesEqual(Uint8List a, Uint8List b) {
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

int _childOffset(int valueOffset, int valueLength, int remainingLength) =>
    valueOffset + (valueLength - remainingLength);
