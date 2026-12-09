// SPDX-License-Identifier: Apache-2.0
//
// Bounded allocation-free TLS 1.3 extension-block decoding.
//
// TLS handshake messages carry vectors of `Extension` values.
// Each vector is encoded as one two-byte payload length
// followed by zero or more entries, where every entry
// contains a two-byte type, a two-byte data length, and the
// exact opaque data bytes.

import 'dart:collection';
import 'dart:typed_data';

/// Largest extension count retained by this package.
const int maxExtensions = 64;

/// Largest payload representable by TLS's two-byte vector length.
const int maxExtensionBlockPayloadLength = 0xffff;

/// Stable payload-free failures for limits and
/// extension-block framing.
enum ExtensionBlockError implements Exception {
  /// A caller-owned byte or count limit was outside reviewed bounds.
  invalidLimits,

  /// The two-byte extension-vector length was absent or incomplete.
  missingBlockLength,

  /// The declared vector length did not equal the complete remaining input.
  blockLengthMismatch,

  /// The exact vector payload exceeded the caller-owned byte ceiling.
  blockTooLong,

  /// An extension's four-byte type-and-length header was incomplete.
  truncatedExtensionHeader,

  /// An extension's declared opaque data was incomplete.
  truncatedExtensionData,

  /// The vector contained more entries than the caller-owned count ceiling.
  tooManyExtensions,

  /// One extension type appeared more than once in the same vector.
  duplicateExtension;

  /// The reference `Display` message.
  String get message => switch (this) {
        ExtensionBlockError.invalidLimits =>
          'invalid TLS extension-block limits',
        ExtensionBlockError.missingBlockLength =>
          'missing TLS extension-block length',
        ExtensionBlockError.blockLengthMismatch =>
          'TLS extension-block length mismatch',
        ExtensionBlockError.blockTooLong =>
          'TLS extension block exceeds byte limit',
        ExtensionBlockError.truncatedExtensionHeader =>
          'truncated TLS extension header',
        ExtensionBlockError.truncatedExtensionData =>
          'truncated TLS extension data',
        ExtensionBlockError.tooManyExtensions =>
          'TLS extension block exceeds count limit',
        ExtensionBlockError.duplicateExtension =>
          'duplicate TLS extension type',
      };

  @override
  String toString() => message;
}

/// Caller-owned resource limits for one encoded extension block.
bool _validCount(int maxExtensionCount) =>
    maxExtensionCount >= 1 && maxExtensionCount <= maxExtensions;

final class ExtensionBlockLimits {
  const ExtensionBlockLimits._(this._maxPayloadLength, this._maxExtensions);

  /// Validate one payload-byte ceiling and one nonzero
  /// entry-count ceiling. Negative inputs are unrepresentable
  /// as the reference `usize` parameters, so they join the
  /// invalid channel; the zero extension count the reference
  /// rejects is covered by the same lower bound.
  factory ExtensionBlockLimits(int maxPayloadLength, int maxExtensionCount) {
    if (maxPayloadLength < 0 ||
        maxPayloadLength > maxExtensionBlockPayloadLength ||
        !_validCount(maxExtensionCount)) {
      throw ExtensionBlockError.invalidLimits;
    }
    return ExtensionBlockLimits._(maxPayloadLength, maxExtensionCount);
  }

  final int _maxPayloadLength;
  final int _maxExtensions;

  /// Return the maximum accepted extension-vector payload length.
  int get maxPayloadLength => _maxPayloadLength;

  /// Return the maximum accepted number of extension entries.
  int get maxExtensions => _maxExtensions;

  @override
  bool operator ==(Object other) =>
      other is ExtensionBlockLimits &&
      other._maxPayloadLength == _maxPayloadLength &&
      other._maxExtensions == _maxExtensions;

  @override
  int get hashCode => Object.hash(_maxPayloadLength, _maxExtensions);

  @override
  String toString() =>
      'ExtensionBlockLimits { max_payload_length: $_maxPayloadLength, '
      'max_extensions: $_maxExtensions }';
}

/// One exact two-byte TLS extension type.
///
/// The value is syntax only. It does not prove that the type
/// is registered, supported, or authorized in a particular
/// handshake message.
final class ExtensionType {
  const ExtensionType._(this._wireValue);

  /// Retain one exact extension-type wire value without
  /// applying a registry. Values outside `0..65535` are
  /// unrepresentable as the reference `u16`.
  factory ExtensionType.fromWireValue(int value) {
    if (value < 0 || value > 0xffff) {
      throw ArgumentError.value(value, 'value', 'must fit in 16 bits');
    }
    return ExtensionType._(value);
  }

  final int _wireValue;

  /// Return the exact retained extension-type wire value.
  int get wireValue => _wireValue;

  @override
  bool operator ==(Object other) =>
      other is ExtensionType && other._wireValue == _wireValue;

  @override
  int get hashCode => _wireValue;

  @override
  String toString() => 'ExtensionType($_wireValue)';
}

/// One structurally decoded TLS extension in wire order.
///
/// The data view aliases the decoded input (the reference
/// `&[u8]` borrow); callers must not mutate borrowed bytes.
final class Extension {
  const Extension._(this._extensionType, this._data);

  final ExtensionType _extensionType;
  final Uint8List _data;

  /// Return this entry's exact unclassified extension type.
  ExtensionType get extensionType => _extensionType;

  /// Borrow this entry's complete opaque extension data.
  Uint8List get data => _data;

  @override
  bool operator ==(Object other) =>
      other is Extension &&
      other._extensionType == _extensionType &&
      _bytesEqual(other._data, _data);

  @override
  int get hashCode => Object.hash(_extensionType, Object.hashAll(_data));

  @override
  String toString() => 'Extension { extension_type: $_extensionType, '
      'data_length: ${_data.length}, data: "[OPAQUE]" }';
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

/// One exact decoded TLS extension vector with borrowed entries.
final class ExtensionBlock {
  ExtensionBlock._(List<Extension> entries, this._payloadLength)
      : _entries = UnmodifiableListView(entries);

  final List<Extension> _entries;
  final int _payloadLength;

  /// Return the number of retained extension entries.
  int get length => _entries.length;

  /// Return whether this syntactically valid extension vector is empty.
  bool get isEmpty => _entries.isEmpty;

  /// Return the exact declared payload length, excluding its
  /// two-byte prefix.
  int get payloadLength => _payloadLength;

  /// Borrow the decoded entries in their original wire order.
  List<Extension> get entries => _entries;

  /// Return the unique entry with one exact type, if present.
  Extension? find(ExtensionType extensionType) {
    for (final entry in _entries) {
      if (entry._extensionType == extensionType) {
        return entry;
      }
    }
    return null;
  }

  @override
  String toString() => 'ExtensionBlock { entry_count: $length, '
      'payload_length: $_payloadLength, entry_data: "[OPAQUE]", .. }';
}

/// Decode one exact two-byte-length-prefixed TLS extension vector.
///
/// The complete caller input must contain exactly one vector:
/// trailing bytes are rejected by the same declared-length
/// equality check as truncation. Unknown extension types and
/// opaque data are retained without interpretation. Duplicate
/// types fail closed before a second value is retained.
ExtensionBlock decodeExtensionBlock(
  Uint8List input,
  ExtensionBlockLimits limits,
) {
  if (input.length < 2) {
    throw ExtensionBlockError.missingBlockLength;
  }

  final payloadLength = (input[0] << 8) | input[1];
  final payloadStart = 2;
  if (input.length - payloadStart != payloadLength) {
    throw ExtensionBlockError.blockLengthMismatch;
  }
  if (payloadLength > limits.maxPayloadLength) {
    throw ExtensionBlockError.blockTooLong;
  }

  final entries = <Extension>[];
  var offset = 0;
  while (offset < payloadLength) {
    if (entries.length >= limits.maxExtensions) {
      throw ExtensionBlockError.tooManyExtensions;
    }
    if (payloadLength - offset < 4) {
      throw ExtensionBlockError.truncatedExtensionHeader;
    }

    final extensionType = ExtensionType._(
      (input[payloadStart + offset] << 8) | input[payloadStart + offset + 1],
    );
    final dataLength = (input[payloadStart + offset + 2] << 8) |
        input[payloadStart + offset + 3];
    final dataStart = offset + 4;
    // Both addends are at most 65535, so the sum cannot wrap.
    final dataEnd = dataStart + dataLength;
    if (dataEnd > payloadLength) {
      throw ExtensionBlockError.truncatedExtensionData;
    }
    if (entries.any((entry) => entry._extensionType == extensionType)) {
      throw ExtensionBlockError.duplicateExtension;
    }

    entries.add(
      Extension._(
        extensionType,
        Uint8List.view(
          input.buffer,
          input.offsetInBytes + payloadStart + dataStart,
          dataLength,
        ),
      ),
    );
    offset = dataEnd;
  }

  return ExtensionBlock._(entries, payloadLength);
}
