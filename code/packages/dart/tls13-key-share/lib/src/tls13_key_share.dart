library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 key-share framing.
//
// This package validates and frames public TLS 1.3 `KeyShareEntry` values
// under the repository-owned named-group policy. Client shares and their exact
// complete extension data are retained without allocation, and one ServerHello
// share must select a group from the exact retained client offer.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';

/// Maximum retained client key shares, matching the reviewed group registry.
const int maxKeyShareEntries = supportedNamedGroupCount;

/// Stable limit-construction failures retaining no caller values.
enum KeyShareLimitsErrorKind {
  /// The caller supplied a zero entry ceiling.
  zeroMaximumEntries,

  /// The caller ceiling exceeds the reviewed named-group registry.
  maximumEntriesTooLarge;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        KeyShareLimitsErrorKind.zeroMaximumEntries => 'ZeroMaximumEntries',
        KeyShareLimitsErrorKind.maximumEntriesTooLarge =>
          'MaximumEntriesTooLarge',
      };
}

/// A redacted key-share limit failure.
final class KeyShareLimitsError implements Exception {
  const KeyShareLimitsError._(this._kind);

  final KeyShareLimitsErrorKind _kind;

  /// Return the stable payload-free failure category.
  KeyShareLimitsErrorKind get kind => _kind;

  /// The reference `{:?}` spelling.
  String get debugName => 'KeyShareLimitsError { kind: ${_kind.debugName} }';

  /// The reference's `Display` rendering.
  @override
  String toString() => 'TLS 1.3 key-share limits error ${_kind.debugName}';

  @override
  bool operator ==(Object other) =>
      other is KeyShareLimitsError && other._kind == _kind;

  @override
  int get hashCode => _kind.hashCode;
}

/// Validated caller-owned work limits for ClientHello decoding.
final class KeyShareLimits {
  const KeyShareLimits._(this._maximumEntries);

  /// Validate a nonzero entry ceiling within the reviewed group registry.
  ///
  /// Negative ceilings are unrepresentable as the reference
  /// `usize` and join the zero channel.
  factory KeyShareLimits(int maximumEntries) {
    if (maximumEntries <= 0) {
      throw const KeyShareLimitsError._(
        KeyShareLimitsErrorKind.zeroMaximumEntries,
      );
    }
    if (maximumEntries > maxKeyShareEntries) {
      throw const KeyShareLimitsError._(
        KeyShareLimitsErrorKind.maximumEntriesTooLarge,
      );
    }
    return KeyShareLimits._(maximumEntries);
  }

  final int _maximumEntries;

  /// Return the validated retained-entry ceiling.
  int get maximumEntries => _maximumEntries;

  @override
  bool operator ==(Object other) =>
      other is KeyShareLimits && other._maximumEntries == _maximumEntries;

  @override
  int get hashCode => _maximumEntries;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'KeyShareLimits { maximum_entries: $_maximumEntries }';
}

/// Stable key-share failures retaining no group, key, length, or output data.
sealed class KeyShareErrorKind {
  const KeyShareErrorKind();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// ClientHello extension data is missing its vector-length field.
final class TruncatedClientVectorLength extends KeyShareErrorKind {
  const TruncatedClientVectorLength();

  @override
  String get debugName => 'TruncatedClientVectorLength';

  @override
  bool operator ==(Object other) => other is TruncatedClientVectorLength;

  @override
  int get hashCode => 0;
}

/// The declared ClientHello vector length does not consume the exact input.
final class ClientVectorLengthMismatch extends KeyShareErrorKind {
  const ClientVectorLengthMismatch();

  @override
  String get debugName => 'ClientVectorLengthMismatch';

  @override
  bool operator ==(Object other) => other is ClientVectorLengthMismatch;

  @override
  int get hashCode => 1;
}

/// Legacy category retained for source compatibility; it is no longer emitted.
final class EmptyClientShareList extends KeyShareErrorKind {
  const EmptyClientShareList();

  @override
  String get debugName => 'EmptyClientShareList';

  @override
  bool operator ==(Object other) => other is EmptyClientShareList;

  @override
  int get hashCode => 2;
}

/// The caller or wire input exceeds the retained-entry ceiling.
final class TooManyClientShares extends KeyShareErrorKind {
  const TooManyClientShares();

  @override
  String get debugName => 'TooManyClientShares';

  @override
  bool operator ==(Object other) => other is TooManyClientShares;

  @override
  int get hashCode => 3;
}

/// A key-share entry is missing its complete group and length header.
final class TruncatedEntryHeader extends KeyShareErrorKind {
  const TruncatedEntryHeader();

  @override
  String get debugName => 'TruncatedEntryHeader';

  @override
  bool operator ==(Object other) => other is TruncatedEntryHeader;

  @override
  int get hashCode => 4;
}

/// A key-exchange length does not consume the exact entry bytes.
final class KeyExchangeLengthMismatch extends KeyShareErrorKind {
  const KeyExchangeLengthMismatch();

  @override
  String get debugName => 'KeyExchangeLengthMismatch';

  @override
  bool operator ==(Object other) => other is KeyExchangeLengthMismatch;

  @override
  int get hashCode => 5;
}

/// One ClientHello list repeats a named group.
final class DuplicateNamedGroupShare extends KeyShareErrorKind {
  const DuplicateNamedGroupShare();

  @override
  String get debugName => 'DuplicateNamedGroup';

  @override
  bool operator ==(Object other) => other is DuplicateNamedGroupShare;

  @override
  int get hashCode => 6;
}

/// Named-group selection or exact-length validation failed.
final class NamedGroupPolicyFailure extends KeyShareErrorKind {
  const NamedGroupPolicyFailure(this.cause);

  /// The retained dependency failure (never rendered).
  final PolicyError cause;

  @override
  String get debugName => 'NamedGroupPolicy(${switch (cause) {
        UnknownNamedGroup() => 'UnknownNamedGroup',
        EmptyPolicy() => 'EmptyPolicy',
        DuplicateNamedGroup() => 'DuplicateNamedGroup',
        DisallowedNamedGroup() => 'DisallowedNamedGroup',
        InvalidKeyExchangeLength() => 'InvalidKeyExchangeLength',
        InvalidSharedSecretLength() => 'InvalidSharedSecretLength',
      }})';

  @override
  bool operator ==(Object other) =>
      other is NamedGroupPolicyFailure && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// The complete ClientHello vector length cannot be represented on wire.
final class EncodedLengthOverflow extends KeyShareErrorKind {
  const EncodedLengthOverflow();

  @override
  String get debugName => 'EncodedLengthOverflow';

  @override
  bool operator ==(Object other) => other is EncodedLengthOverflow;

  @override
  int get hashCode => 7;
}

/// Caller-owned output cannot hold the complete encoded extension data.
final class OutputTooSmall extends KeyShareErrorKind {
  const OutputTooSmall();

  @override
  String get debugName => 'OutputTooSmall';

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 8;
}

/// ServerHello selected a group absent from the exact retained client offer.
final class ServerGroupNotOffered extends KeyShareErrorKind {
  const ServerGroupNotOffered();

  @override
  String get debugName => 'ServerGroupNotOffered';

  @override
  bool operator ==(Object other) => other is ServerGroupNotOffered;

  @override
  int get hashCode => 9;
}

/// A redacted TLS 1.3 key-share failure.
final class KeyShareError implements Exception {
  const KeyShareError._(this._kind);

  final KeyShareErrorKind _kind;

  /// Return the stable payload-free failure category.
  KeyShareErrorKind get kind => _kind;

  /// The reference `{:?}` spelling.
  String get debugName => 'KeyShareError { kind: ${_kind.debugName} }';

  /// The reference's `Display` rendering.
  @override
  String toString() => 'TLS 1.3 key-share error ${_kind.debugName}';

  @override
  bool operator ==(Object other) =>
      other is KeyShareError && other._kind == _kind;

  @override
  int get hashCode => _kind.hashCode;
}

/// One policy-authorized public TLS key-share entry.
///
/// The value binds the selected group metadata to the exact
/// caller-borrowed public key-exchange bytes.
final class ClientKeyShareEntry {
  const ClientKeyShareEntry._(this._selectedGroup, this._keyExchange);

  final SelectedNamedGroup _selectedGroup;
  final Uint8List _keyExchange;

  /// Return the exact policy-selected group metadata.
  SelectedNamedGroup get selectedGroup => _selectedGroup;

  /// Return the exact public key-exchange bytes validated for that group.
  Uint8List get keyExchange => _keyExchange;

  /// Byte-exact with the reference's opaque `Debug`.
  @override
  String toString() => 'ClientKeyShareEntry';
}

/// Validate one client key share under exact named-group policy.
ClientKeyShareEntry validateClientKeyShare(
  NamedGroupPolicy policy,
  int wireGroup,
  Uint8List keyExchange,
) {
  final SelectedNamedGroup selectedGroup;
  try {
    selectedGroup = policy.select(wireGroup);
  } on PolicyError catch (cause) {
    throw KeyShareError._(NamedGroupPolicyFailure(cause));
  }
  try {
    selectedGroup.validateKeyExchangeLength(keyExchange.length);
  } on PolicyError catch (cause) {
    throw KeyShareError._(NamedGroupPolicyFailure(cause));
  }
  return ClientKeyShareEntry._(selectedGroup, keyExchange);
}

/// Exact encoded ClientHello `key_share` extension data.
final class EncodedClientKeyShares {
  const EncodedClientKeyShares._(this._bytes);

  final Uint8List _bytes;

  /// Return the exact two-byte-length-prefixed extension data.
  Uint8List get asBytes => _bytes;

  /// Byte-exact with the reference's opaque `Debug`.
  @override
  String toString() => 'EncodedClientKeyShares';
}

/// Encode a duplicate-free ClientHello key-share list.
///
/// An empty list emits the exact `00 00` vector used to request a
/// HelloRetryRequest group selection round trip.
///
/// Complete list, wire-length, and output-capacity checks finish before output
/// changes. Extra output capacity remains untouched.
EncodedClientKeyShares encodeClientKeyShares(
  List<ClientKeyShareEntry> entries,
  Uint8List output,
) {
  _validateEntryCollection(entries);

  // Validated entries carry group-exact key-exchange lengths
  // (32 or 65 bytes) and at most two exist, so the payload is
  // at most 138 bytes: the reference's overflow arms are dead
  // and only the capacity check is live.
  var payloadLength = 0;
  for (final entry in entries) {
    payloadLength += 4 + entry.keyExchange.length;
  }
  final encodedLength = payloadLength + 2;
  if (output.length < encodedLength) {
    throw const KeyShareError._(OutputTooSmall());
  }

  output[0] = (payloadLength >> 8) & 0xff;
  output[1] = payloadLength & 0xff;
  var cursor = 2;
  for (final entry in entries) {
    final wireId = entry.selectedGroup.parameters.group.wireId;
    output[cursor] = (wireId >> 8) & 0xff;
    output[cursor + 1] = wireId & 0xff;
    final keyLength = entry.keyExchange.length;
    output[cursor + 2] = (keyLength >> 8) & 0xff;
    output[cursor + 3] = keyLength & 0xff;
    cursor += 4;
    output.setRange(cursor, cursor + keyLength, entry.keyExchange);
    cursor += keyLength;
  }
  return EncodedClientKeyShares._(
    Uint8List.view(output.buffer, output.offsetInBytes, encodedLength),
  );
}

/// Decoded ClientHello key shares bound to policy-selected groups.
///
/// The value retains the exact complete extension data and public
/// key-exchange bytes supplied by the peer.
final class DecodedClientKeyShares {
  DecodedClientKeyShares._(
      this._extensionData, List<ClientKeyShareEntry> entries)
      : _entries = List<ClientKeyShareEntry>.unmodifiable(entries);

  final Uint8List _extensionData;
  final List<ClientKeyShareEntry> _entries;

  /// Borrow the exact two-byte-length-prefixed ClientHello extension data.
  Uint8List get extensionData => _extensionData;

  /// Return the number of retained entries.
  int get length => _entries.length;

  /// Return whether no entries were retained.
  bool get isEmpty => _entries.isEmpty;

  /// Iterate over retained entries in wire order.
  Iterable<ClientKeyShareEntry> get entries => _entries;

  bool _containsGroup(NamedGroup group) => _entries.any(
        (entry) => entry.selectedGroup.parameters.group == group,
      );

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'DecodedClientKeyShares { entry_count: ${_entries.length} }';
}

/// Decode exact ClientHello `key_share` extension data.
DecodedClientKeyShares decodeClientKeyShares(
  Uint8List input,
  NamedGroupPolicy policy,
  KeyShareLimits limits,
) {
  if (input.length < 2) {
    throw const KeyShareError._(TruncatedClientVectorLength());
  }
  final declaredLength = (input[0] << 8) | input[1];
  if (declaredLength != input.length - 2) {
    throw const KeyShareError._(ClientVectorLengthMismatch());
  }
  final entries = <ClientKeyShareEntry>[];
  var cursor = 2;
  while (cursor < input.length) {
    if (entries.length == limits.maximumEntries) {
      throw const KeyShareError._(TooManyClientShares());
    }
    if (input.length - cursor < 4) {
      throw const KeyShareError._(TruncatedEntryHeader());
    }
    final wireGroup = (input[cursor] << 8) | input[cursor + 1];
    final keyLength = (input[cursor + 2] << 8) | input[cursor + 3];
    cursor += 4;
    // The cursor never exceeds the input length and the
    // key-exchange length fits u16, so the sum cannot
    // overflow: only the bounds check is live.
    final end = cursor + keyLength;
    if (end > input.length) {
      throw const KeyShareError._(KeyExchangeLengthMismatch());
    }
    final entry = validateClientKeyShare(
      policy,
      wireGroup,
      Uint8List.view(input.buffer, input.offsetInBytes + cursor, keyLength),
    );
    final group = entry.selectedGroup.parameters.group;
    if (entries.any(
      (prior) => prior.selectedGroup.parameters.group == group,
    )) {
      throw const KeyShareError._(DuplicateNamedGroupShare());
    }
    entries.add(entry);
    cursor = end;
  }
  return DecodedClientKeyShares._(input, entries);
}

/// One exact ServerHello key share bound to the retained client offer.
final class DecodedServerKeyShare {
  const DecodedServerKeyShare._(this._entry, this._offeredClientShares);

  final ClientKeyShareEntry _entry;
  final DecodedClientKeyShares _offeredClientShares;

  /// Return the exact policy-selected server group metadata.
  SelectedNamedGroup get selectedGroup => _entry.selectedGroup;

  /// Return the exact public server key-exchange bytes.
  Uint8List get keyExchange => _entry.keyExchange;

  /// Return the exact retained client offer used for selection binding.
  DecodedClientKeyShares get offeredClientShares => _offeredClientShares;

  /// Byte-exact with the reference's opaque `Debug`.
  @override
  String toString() => 'DecodedServerKeyShare';
}

/// Decode one exact ServerHello `KeyShareEntry` and bind it to the client offer.
DecodedServerKeyShare decodeServerKeyShare(
  Uint8List input,
  NamedGroupPolicy policy,
  DecodedClientKeyShares offeredClientShares,
) {
  if (input.length < 4) {
    throw const KeyShareError._(TruncatedEntryHeader());
  }
  final wireGroup = (input[0] << 8) | input[1];
  final keyLength = (input[2] << 8) | input[3];
  if (keyLength != input.length - 4) {
    throw const KeyShareError._(KeyExchangeLengthMismatch());
  }
  final entry = validateClientKeyShare(
    policy,
    wireGroup,
    Uint8List.view(input.buffer, input.offsetInBytes + 4, keyLength),
  );
  if (!offeredClientShares._containsGroup(
    entry.selectedGroup.parameters.group,
  )) {
    throw const KeyShareError._(ServerGroupNotOffered());
  }
  return DecodedServerKeyShare._(entry, offeredClientShares);
}

void _validateEntryCollection(List<ClientKeyShareEntry> entries) {
  if (entries.length > maxKeyShareEntries) {
    throw const KeyShareError._(TooManyClientShares());
  }
  for (var index = 0; index < entries.length; index++) {
    final group = entries[index].selectedGroup.parameters.group;
    if (entries
        .sublist(0, index)
        .any((prior) => prior.selectedGroup.parameters.group == group)) {
      throw const KeyShareError._(DuplicateNamedGroupShare());
    }
  }
}
