library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 `supported_versions` framing and selection policy.
//
// TLS 1.3 moves version negotiation out of the legacy ClientHello and
// ServerHello version fields and into extension type 43. A client sends a
// one-byte-length-prefixed preference list, while a server sends exactly one
// selected two-byte version. Keeping those two wire shapes separate prevents
// a caller from accidentally interpreting one in the other context.

import 'dart:typed_data';

/// The IANA extension type for `supported_versions`.
const int supportedVersionsExtensionType = 43;

/// TLS 1.3's protocol version wire identifier.
const int tls13Version = 0x0304;

/// RFC 8446's maximum number of two-byte versions in the ClientHello vector.
const int maxClientVersionCount = 127;

/// The maximum encoded ClientHello extension-data length, including its
/// one-byte vector-length field.
const int maxClientExtensionDataLength = 255;

/// Stable, payload-free version framing and policy failures.
///
/// No variant retains a caller's version identifiers, input
/// bytes, output capacity, or configured preference order.
/// Dart carries the `Display` text (single rendering channel);
/// the `{:?}` spelling is exposed as [debugName].
enum VersionError implements Exception {
  /// A client offer contained no versions.
  emptyOffer('empty TLS version offer'),

  /// The offer exceeded RFC 8446's 254-byte vector ceiling.
  tooManyVersions('TLS version offer exceeds the vector limit'),

  /// The same version identifier appeared more than once.
  duplicateVersion('duplicate TLS version in offer'),

  /// A TLS 1.3 client offer omitted TLS 1.3.
  missingTls13('TLS 1.3 is absent from the version offer'),

  /// Caller-owned output could not hold the complete encoded offer.
  outputTooSmall('output is too small for the TLS version offer'),

  /// Server extension data was not exactly one two-byte version.
  malformedServerSelection('malformed TLS server version selection'),

  /// The server selected a version absent from the original client offer.
  unofferedServerSelection('server selected an unoffered TLS version'),

  /// The server selected a version earlier than TLS 1.3.
  serverSelectedPriorVersion('server selected a version before TLS 1.3'),

  /// The server selected a later version this TLS 1.3 package cannot use.
  unsupportedServerSelection('server selected an unsupported TLS version');

  const VersionError(this._display);

  final String _display;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        VersionError.emptyOffer => 'EmptyOffer',
        VersionError.tooManyVersions => 'TooManyVersions',
        VersionError.duplicateVersion => 'DuplicateVersion',
        VersionError.missingTls13 => 'MissingTls13',
        VersionError.outputTooSmall => 'OutputTooSmall',
        VersionError.malformedServerSelection => 'MalformedServerSelection',
        VersionError.unofferedServerSelection => 'UnofferedServerSelection',
        VersionError.serverSelectedPriorVersion => 'ServerSelectedPriorVersion',
        VersionError.unsupportedServerSelection => 'UnsupportedServerSelection',
      };

  /// The reference's `Display` rendering.
  @override
  String toString() => _display;
}

/// One validated, borrowed ClientHello version preference list.
///
/// The caller owns the slice and its ordering. Construction
/// bounds all later work to at most 127 entries, rejects
/// duplicates, and proves that TLS 1.3 is among the versions
/// the caller is prepared to negotiate. Unknown values are
/// retained because RFC 8446 requires peers to ignore unknown
/// versions.
final class ClientVersionOffer {
  const ClientVersionOffer._(this._versions);

  /// Validate a bounded, duplicate-free preference list containing TLS 1.3.
  ///
  /// The versions are copied, not aliased: the reference
  /// borrow is immutable, so post-construction mutation
  /// cannot break the validated offer there; the copy
  /// preserves that guarantee here. Identifiers outside
  /// `0..65535` are unrepresentable as the reference `u16`
  /// values and throw [ArgumentError].
  factory ClientVersionOffer(List<int> versions) {
    if (versions.isEmpty) {
      throw VersionError.emptyOffer;
    }
    if (versions.length > maxClientVersionCount) {
      throw VersionError.tooManyVersions;
    }

    var containsTls13 = false;
    for (var index = 0; index < versions.length; index++) {
      final version = versions[index];
      if (version < 0 || version > 0xffff) {
        throw ArgumentError.value(
          version,
          'versions[$index]',
          'must fit in 16 bits',
        );
      }
      if (version == tls13Version) {
        containsTls13 = true;
      }
      if (versions.sublist(0, index).contains(version)) {
        throw VersionError.duplicateVersion;
      }
    }
    if (!containsTls13) {
      throw VersionError.missingTls13;
    }

    return ClientVersionOffer._(List<int>.of(versions));
  }

  final List<int> _versions;

  /// Return the number of configured versions.
  int get length => _versions.length;

  /// Return whether this offer is empty.
  ///
  /// Validated offers are never empty, so this is always
  /// false for a value built by the factory.
  bool get isEmpty => _versions.isEmpty;

  /// Return whether a version is present in the offer.
  bool contains(int version) => _versions.contains(version);

  /// Return the version at one preference index, or null when
  /// the index is out of range.
  int? get(int index) =>
      index < 0 || index >= _versions.length ? null : _versions[index];

  /// Return the complete encoded ClientHello extension-data length.
  int get encodedLength => 1 + _versions.length * 2;

  /// Encode the ClientHello extension data into caller-owned output.
  ///
  /// The first byte is the two-byte version vector length.
  /// Capacity is checked before the output is changed, so
  /// failure is atomic. Returns the encoded length.
  int encode(Uint8List output) {
    final encodedLength = this.encodedLength;
    if (output.length < encodedLength) {
      throw VersionError.outputTooSmall;
    }

    output[0] = _versions.length * 2;
    for (var i = 0; i < _versions.length; i++) {
      output[1 + 2 * i] = (_versions[i] >> 8) & 0xff;
      output[1 + 2 * i + 1] = _versions[i] & 0xff;
    }
    return encodedLength;
  }

  /// Validate one ServerHello or HelloRetryRequest selected version.
  ///
  /// RFC 8446 gives both messages the same two-byte encoding. This method
  /// first binds the response to the original offer, then rejects versions
  /// before TLS 1.3 and later versions whose semantics this package does not
  /// implement.
  SelectedTls13Version validateServerSelection(Uint8List extensionData) {
    if (extensionData.length != 2) {
      throw VersionError.malformedServerSelection;
    }
    final selected = (extensionData[0] << 8) | extensionData[1];
    if (!contains(selected)) {
      throw VersionError.unofferedServerSelection;
    }
    if (selected < tls13Version) {
      throw VersionError.serverSelectedPriorVersion;
    }
    if (selected != tls13Version) {
      throw VersionError.unsupportedServerSelection;
    }
    return SelectedTls13Version._(selected);
  }

  @override
  bool operator ==(Object other) =>
      other is ClientVersionOffer && _versionsEqual(other._versions, _versions);

  @override
  int get hashCode => Object.hashAll(_versions);

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'ClientVersionOffer { version_count: ${_versions.length}, '
      'contains_tls13: ${contains(tls13Version)}, .. }';
}

bool _versionsEqual(List<int> a, List<int> b) {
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

/// A server version selection proven to be offered and exactly TLS 1.3.
final class SelectedTls13Version {
  const SelectedTls13Version._(this._wireId);

  final int _wireId;

  /// Return the selected protocol-version wire identifier.
  int get wireId => _wireId;

  @override
  bool operator ==(Object other) =>
      other is SelectedTls13Version && other._wireId == _wireId;

  @override
  int get hashCode => _wireId;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'SelectedTls13Version { wire_id: $_wireId }';
}
