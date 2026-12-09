// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS Application-Layer Protocol Negotiation extension
// data: a client offer, a decoded protocol list, and the server
// selection binding against one exact offer. Protocol
// enablement and handshake placement stay with caller policy.

import 'dart:typed_data';

/// The TLS extension type for `application_layer_protocol_negotiation`.
const int alpnExtensionType = 16;

/// Maximum protocol-name length from RFC 7301's `ProtocolName` syntax.
const int maxAlpnProtocolNameLength = 255;

/// Fixed work bound supported by this package.
const int maxAlpnProtocolCount = 64;

/// Maximum ALPN extension-data length admitted by the TLS extension envelope.
const int maxAlpnExtensionDataLength = 65535;

/// Stable, payload-free ALPN framing and policy failures.
sealed class AlpnError implements Exception {
  const AlpnError();
}

/// A caller-selected decode count ceiling was zero or exceeded the package bound.
final class InvalidProtocolCountLimit extends AlpnError {
  const InvalidProtocolCountLimit();

  @override
  bool operator ==(Object other) => other is InvalidProtocolCountLimit;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid ALPN protocol-count limit';
}

/// A client offer or decoded protocol list was empty.
final class EmptyProtocolList extends AlpnError {
  const EmptyProtocolList();

  @override
  bool operator ==(Object other) => other is EmptyProtocolList;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'empty ALPN protocol list';
}

/// The list exceeded the selected protocol-count ceiling.
final class TooManyProtocols extends AlpnError {
  const TooManyProtocols();

  @override
  bool operator ==(Object other) => other is TooManyProtocols;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'ALPN protocol list exceeds its count limit';
}

/// One protocol name was empty.
final class EmptyProtocolName extends AlpnError {
  const EmptyProtocolName();

  @override
  bool operator ==(Object other) => other is EmptyProtocolName;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'empty ALPN protocol name';
}

/// One configured protocol name exceeded 255 bytes.
final class ProtocolNameTooLong extends AlpnError {
  const ProtocolNameTooLong();

  @override
  bool operator ==(Object other) => other is ProtocolNameTooLong;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'ALPN protocol name exceeds 255 bytes';
}

/// The same opaque protocol name appeared more than once.
final class DuplicateProtocol extends AlpnError {
  const DuplicateProtocol();

  @override
  bool operator ==(Object other) => other is DuplicateProtocol;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'duplicate ALPN protocol name';
}

/// The complete extension data cannot fit the TLS extension envelope.
final class ExtensionDataTooLong extends AlpnError {
  const ExtensionDataTooLong();

  @override
  bool operator ==(Object other) => other is ExtensionDataTooLong;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'ALPN extension data exceeds the TLS limit';
}

/// The encoded list was truncated, had trailing bytes, or had a false length.
final class MalformedProtocolList extends AlpnError {
  const MalformedProtocolList();

  @override
  bool operator ==(Object other) => other is MalformedProtocolList;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'malformed ALPN protocol list';
}

/// Caller-owned output could not hold the complete encoded offer.
final class OutputTooSmall extends AlpnError {
  const OutputTooSmall();

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'output is too small for the ALPN protocol list';
}

/// Server extension data did not contain exactly one well-formed protocol.
final class MalformedServerSelection extends AlpnError {
  const MalformedServerSelection();

  @override
  bool operator ==(Object other) => other is MalformedServerSelection;

  @override
  int get hashCode => 9;

  @override
  String toString() => 'malformed ALPN server selection';
}

/// The server selected a protocol absent from the original client offer.
final class UnofferedServerSelection extends AlpnError {
  const UnofferedServerSelection();

  @override
  bool operator ==(Object other) => other is UnofferedServerSelection;

  @override
  int get hashCode => 10;

  @override
  String toString() => 'server selected an unoffered ALPN protocol';
}

/// One validated caller-configured client preference list.
///
/// Protocol identifiers remain opaque byte strings. The order is
/// the caller's preference order and is preserved exactly
/// during encoding.
final class ClientAlpnOffer {
  ClientAlpnOffer._(List<Uint8List> protocols, this.encodedLength)
      : _protocols = List.unmodifiable(protocols);

  /// Validate one bounded, duplicate-free client preference list.
  ///
  /// The list structure is copied; the protocol byte arrays
  /// stay borrowed, mirroring the reference's `&'a [&'a [u8]]`.
  factory ClientAlpnOffer(List<Uint8List> protocols) {
    if (protocols.isEmpty) {
      throw const EmptyProtocolList();
    }
    if (protocols.length > maxAlpnProtocolCount) {
      throw const TooManyProtocols();
    }

    var vectorLength = 0;
    for (var index = 0; index < protocols.length; index++) {
      final protocol = protocols[index];
      _validateProtocolName(protocol);
      for (var earlier = 0; earlier < index; earlier++) {
        if (_bytesEqual(protocols[earlier], protocol)) {
          throw const DuplicateProtocol();
        }
      }
      vectorLength += 1 + protocol.length;
    }
    // At most 64 names of at most 255 bytes plus the length
    // prefix always fit the envelope (16,386 < 65,535); the
    // reference's `debug_assert` of the same fact needs no
    // runtime counterpart.
    return ClientAlpnOffer._(List.of(protocols), vectorLength + 2);
  }

  final List<Uint8List> _protocols;
  final int encodedLength;

  /// Return the number of offered protocols.
  int get length => _protocols.length;

  /// Return whether this validated offer is empty.
  ///
  /// A successfully validated offer is never empty.
  bool get isEmpty => _protocols.isEmpty;

  /// Return the exact opaque protocol at one preference index,
  /// or `null` when the index selects no protocol.
  Uint8List? get(int index) {
    if (index < 0 || index >= _protocols.length) {
      return null;
    }
    return _protocols[index];
  }

  /// Return whether the exact opaque protocol was offered.
  bool contains(Uint8List protocol) {
    for (final offered in _protocols) {
      if (_bytesEqual(offered, protocol)) {
        return true;
      }
    }
    return false;
  }

  /// Encode the complete ClientHello ALPN extension data.
  ///
  /// Capacity is checked before output changes, making failure
  /// atomic. Returns the number of bytes used ([encodedLength]).
  int encode(Uint8List output) {
    if (output.length < encodedLength) {
      throw const OutputTooSmall();
    }

    final vectorLength = encodedLength - 2;
    output[0] = (vectorLength >> 8) & 0xff;
    output[1] = vectorLength & 0xff;
    var cursor = 2;
    for (final protocol in _protocols) {
      output[cursor] = protocol.length;
      cursor += 1;
      output.setRange(cursor, cursor + protocol.length, protocol);
      cursor += protocol.length;
    }
    return encodedLength;
  }

  /// Validate one server-selected protocol against this exact offer.
  ///
  /// All framing failures are collapsed to
  /// [MalformedServerSelection] so no partial server value or
  /// count is exposed. A well-formed but unoffered selection
  /// remains distinguishable for protocol-state handling.
  SelectedAlpnProtocol validateServerSelection(Uint8List extensionData) {
    late final DecodedAlpnProtocolList selection;
    try {
      selection = DecodedAlpnProtocolList.decode(extensionData, 1);
    } on AlpnError {
      throw const MalformedServerSelection();
    }
    // A successful decode is never empty, so index zero always
    // resolves; the reference's `.ok_or(...)` is infallible here.
    final protocol = selection.get(0)!;
    if (!contains(protocol)) {
      throw const UnofferedServerSelection();
    }
    return SelectedAlpnProtocol._(protocol);
  }

  // `encodedLength` is a deterministic function of the
  // protocols, so comparing it would add a provably-dead arm;
  // the partition is exact without it.
  @override
  bool operator ==(Object other) {
    if (other is! ClientAlpnOffer) {
      return false;
    }
    if (other._protocols.length != _protocols.length) {
      return false;
    }
    for (var i = 0; i < _protocols.length; i++) {
      if (!_bytesEqual(other._protocols[i], _protocols[i])) {
        return false;
      }
    }
    return true;
  }

  @override
  int get hashCode => Object.hashAll(
      [for (final protocol in _protocols) Object.hashAll(protocol)]);

  /// Byte-exact with the reference's `Debug` impl, including the
  /// non-exhaustive marker: protocols never render.
  @override
  String toString() => 'ClientAlpnOffer { protocol_count: $length, .. }';
}

/// One exact validated encoded protocol-name list.
final class DecodedAlpnProtocolList {
  const DecodedAlpnProtocolList._(this._protocolBytes, this._protocolCount);

  /// Decode exact extension data under one caller-selected work ceiling.
  ///
  /// Non-positive ceilings join the reference's zero channel:
  /// the reference rejects `0` and over-maximum with one error.
  factory DecodedAlpnProtocolList.decode(
      Uint8List extensionData, int maximumProtocolCount) {
    if (maximumProtocolCount <= 0 ||
        maximumProtocolCount > maxAlpnProtocolCount) {
      throw const InvalidProtocolCountLimit();
    }
    if (extensionData.length > maxAlpnExtensionDataLength) {
      throw const ExtensionDataTooLong();
    }
    if (extensionData.length < 2) {
      throw const MalformedProtocolList();
    }
    final declaredLength = (extensionData[0] << 8) | extensionData[1];
    final protocolBytes = Uint8List.sublistView(extensionData, 2);
    if (declaredLength != protocolBytes.length) {
      throw const MalformedProtocolList();
    }
    if (protocolBytes.isEmpty) {
      throw const EmptyProtocolList();
    }

    var cursor = 0;
    var protocolCount = 0;
    while (cursor < protocolBytes.length) {
      final protocolStart = cursor;
      final nameLength = protocolBytes[cursor];
      cursor += 1;
      if (nameLength == 0) {
        throw const EmptyProtocolName();
      }
      // Offsets stay below 64 KiB throughout, so the addition
      // cannot overflow 64-bit integers; the reference's
      // `checked_add` only guards smaller targets.
      final nameEnd = cursor + nameLength;
      if (nameEnd > protocolBytes.length) {
        throw const MalformedProtocolList();
      }
      final protocol = Uint8List.sublistView(protocolBytes, cursor, nameEnd);
      protocolCount += 1;
      if (protocolCount > maximumProtocolCount) {
        throw const TooManyProtocols();
      }
      if (_encodedPrefixContains(
          Uint8List.sublistView(protocolBytes, 0, protocolStart), protocol)) {
        throw const DuplicateProtocol();
      }
      cursor = nameEnd;
    }

    return DecodedAlpnProtocolList._(protocolBytes, protocolCount);
  }

  final Uint8List _protocolBytes;
  final int _protocolCount;

  /// Return the number of decoded protocol names.
  int get length => _protocolCount;

  /// Return whether this validated list is empty.
  ///
  /// A successfully decoded list is never empty.
  bool get isEmpty => _protocolCount == 0;

  /// Return the exact opaque protocol at one preference index,
  /// or `null` when the index selects no protocol.
  Uint8List? get(int index) {
    if (index < 0) {
      return null;
    }
    final protocols = iter();
    for (var i = 0; i <= index; i++) {
      if (!protocols.moveNext()) {
        return null;
      }
    }
    return protocols.current;
  }

  /// Iterate over exact opaque protocol names in wire order.
  AlpnProtocolIter iter() => AlpnProtocolIter._(_protocolBytes);

  // `protocolCount` is a deterministic function of the
  // validated bytes, so comparing it would add a provably-dead
  // arm; the partition is exact without it.
  @override
  bool operator ==(Object other) =>
      other is DecodedAlpnProtocolList &&
      _bytesEqual(other._protocolBytes, _protocolBytes);

  @override
  int get hashCode => Object.hashAll(_protocolBytes);

  /// Byte-exact with the reference's `Debug` impl, including the
  /// non-exhaustive marker: protocols never render.
  @override
  String toString() =>
      'DecodedAlpnProtocolList { protocol_count: $length, .. }';
}

/// Iterator over a previously validated ALPN protocol-name list.
///
/// Fused: [moveNext] stays `false` once exhausted.
final class AlpnProtocolIter implements Iterator<Uint8List> {
  AlpnProtocolIter._(Uint8List remaining) : _remaining = remaining;

  Uint8List _remaining;
  Uint8List? _current;

  @override
  bool moveNext() {
    if (_remaining.isEmpty) {
      _current = null;
      return false;
    }
    final length = _remaining[0];
    _current = Uint8List.sublistView(_remaining, 1, 1 + length);
    _remaining = Uint8List.sublistView(_remaining, 1 + length);
    return true;
  }

  /// The most recently yielded protocol.
  ///
  /// Throws [StateError] before the first [moveNext] or after
  /// exhaustion, per the Dart iterator contract.
  @override
  Uint8List get current {
    final current = _current;
    if (current == null) {
      throw StateError('no current protocol');
    }
    return current;
  }

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'AlpnProtocolIter';
}

/// One server selection proven to be well formed and present in the offer.
final class SelectedAlpnProtocol {
  const SelectedAlpnProtocol._(this._protocol);

  final Uint8List _protocol;

  /// Return the exact opaque server-selected protocol bytes.
  Uint8List get asBytes => _protocol;

  @override
  bool operator ==(Object other) =>
      other is SelectedAlpnProtocol && _bytesEqual(other._protocol, _protocol);

  @override
  int get hashCode => Object.hashAll(_protocol);

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'SelectedAlpnProtocol';
}

void _validateProtocolName(Uint8List protocol) {
  if (protocol.isEmpty) {
    throw const EmptyProtocolName();
  }
  if (protocol.length > maxAlpnProtocolNameLength) {
    throw const ProtocolNameTooLong();
  }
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

/// Whether the length-prefixed encoded `prefix` already contains
/// `expected`, mirroring the reference's duplicate rescan.
bool _encodedPrefixContains(Uint8List prefix, Uint8List expected) {
  var cursor = 0;
  while (cursor < prefix.length) {
    final length = prefix[cursor];
    final protocol =
        Uint8List.sublistView(prefix, cursor + 1, cursor + 1 + length);
    if (_bytesEqual(protocol, expected)) {
      return true;
    }
    cursor += 1 + length;
  }
  return false;
}
