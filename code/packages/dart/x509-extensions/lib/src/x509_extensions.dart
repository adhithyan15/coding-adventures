// SPDX-License-Identifier: Apache-2.0
//
// Bounded RFC 5280 Extensions sequences: a non-empty,
// unique-OID sequence of already generic extensions. This
// library owns no extension registry, certificate policy, or
// cryptographic authority.

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_extension/x509_extension.dart';

/// Maximum number of extensions retained from one certificate.
const int maxX509Extensions = 64;

/// Capitalize the first letter: every Dart `Asn1ErrorKind` /
/// `DerErrorKind` / `X509ExtensionErrorKind` name is the Rust
/// `{:?}` variant with a lowercase initial (`unexpectedTag` vs
/// `UnexpectedTag`), verified against all three enums.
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

/// Stable failure categories. No category retains source bytes.
sealed class X509ExtensionsErrorKind {
  const X509ExtensionsErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509ExtensionsError] rendering.
  String get _debug;
}

final class Structure extends X509ExtensionsErrorKind {
  const Structure(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'Structure(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is Structure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class ExtensionsEmpty extends X509ExtensionsErrorKind {
  const ExtensionsEmpty();

  @override
  String get _debug => 'Empty';

  @override
  bool operator ==(Object other) => other is ExtensionsEmpty;

  @override
  int get hashCode => 0;
}

final class TooManyExtensions extends X509ExtensionsErrorKind {
  const TooManyExtensions();

  @override
  String get _debug => 'TooManyExtensions';

  @override
  bool operator ==(Object other) => other is TooManyExtensions;

  @override
  int get hashCode => 1;
}

final class InvalidExtension extends X509ExtensionsErrorKind {
  const InvalidExtension(this.kind, [this.asn1Kind, this.framingKind]);

  final X509ExtensionErrorKind kind;
  final Asn1ErrorKind? asn1Kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug {
    final inner = _rustVariant(kind.name);
    final asn1 = asn1Kind;
    if (asn1 == null) {
      return 'InvalidExtension($inner)';
    }
    return 'InvalidExtension($inner(${_asn1Debug(asn1, framingKind)}))';
  }

  @override
  bool operator ==(Object other) =>
      other is InvalidExtension &&
      other.kind == kind &&
      other.asn1Kind == asn1Kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, asn1Kind, framingKind);
}

final class DuplicateExtensionId extends X509ExtensionsErrorKind {
  const DuplicateExtensionId();

  @override
  String get _debug => 'DuplicateExtensionId';

  @override
  bool operator ==(Object other) => other is DuplicateExtensionId;

  @override
  int get hashCode => 2;
}

/// A redacted failure at a byte offset local to the Extensions sequence.
final class X509ExtensionsError implements Exception {
  const X509ExtensionsError(this.kind, this.offset);

  final X509ExtensionsErrorKind kind;
  final int offset;

  static X509ExtensionsError _structure(Asn1Exception error) =>
      X509ExtensionsError(
        Structure(error.kind, error.framingKind),
        error.offset,
      );

  static X509ExtensionsError _childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final base =
        error.kind == Asn1ErrorKind.framing ? valueOffset : childOffset;
    return X509ExtensionsError(
      Structure(error.kind, error.framingKind),
      base + error.offset,
    );
  }

  static X509ExtensionsError _extension(
    X509ExtensionError error,
    int childOffset,
  ) =>
      X509ExtensionsError(
        InvalidExtension(error.kind, error.asn1Kind, error.framingKind),
        childOffset + error.offset,
      );

  @override
  bool operator ==(Object other) =>
      other is X509ExtensionsError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind and offset).
  @override
  String toString() => 'X.509 extensions error ${kind._debug} at byte $offset';
}

/// One retained extension with its value-element depth.
///
/// The depth reproduces the reference's `Asn1ContainerContext {
/// depth }` equality component exactly: the value element sits
/// one level below its Extension element.
class _Entry {
  const _Entry(this.value, this.depth);

  final X509ExtensionValue value;
  final int depth;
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

/// One bounded, ordered collection of borrowed generic extensions.
final class X509Extensions {
  X509Extensions._(List<_Entry> entries)
      : _entries = List.unmodifiable(entries);

  final List<_Entry> _entries;

  int get length => _entries.length;

  bool get isEmpty => _entries.isEmpty;

  X509ExtensionValue? get(int index) {
    if (index < 0 || index >= _entries.length) {
      return null;
    }
    return _entries[index].value;
  }

  Iterable<X509ExtensionValue> iter() => _entries.map((entry) => entry.value);

  static bool _sameEntry(_Entry a, _Entry b) =>
      a.depth == b.depth &&
      a.value.critical == b.value.critical &&
      _bytesEqual(a.value.extensionId.encoded, b.value.extensionId.encoded) &&
      _bytesEqual(a.value.extensionValue, b.value.extensionValue);

  @override
  bool operator ==(Object other) {
    if (other is! X509Extensions) {
      return false;
    }
    if (other._entries.length != _entries.length) {
      return false;
    }
    for (var i = 0; i < _entries.length; i++) {
      if (!_sameEntry(other._entries[i], _entries[i])) {
        return false;
      }
    }
    return true;
  }

  @override
  int get hashCode => Object.hashAll([
        for (final entry in _entries)
          Object.hash(
            entry.depth,
            entry.value.critical,
            Object.hashAll(entry.value.extensionId.encoded),
            Object.hashAll(entry.value.extensionValue),
          ),
      ]);

  // No toString: the reference's derived value-`Debug` (the full
  // 64-slot entries array plus nested OID parse metadata) is
  // unpinned by its own suite and leaks extension bytes by
  // design. Behavior is verified through the accessors instead;
  // only the error rendering is mirrored, byte-exactly.
}

/// Decode one exact RFC 5280 `Extensions` sequence.
X509Extensions decodeX509Extensions(
  Asn1Decoder decoder,
  Asn1Element element,
) {
  final valueOffset = element.header.length;
  final valueLength = element.value.length;
  late final Asn1Cursor children;
  try {
    children = decoder.sequence(element);
  } on Asn1Exception catch (error) {
    throw X509ExtensionsError._structure(error);
  }
  final entries = <_Entry>[];
  while (children.remaining.isNotEmpty) {
    final childOffset = valueOffset + (valueLength - children.remaining.length);
    late final Asn1Element child;
    try {
      // A non-empty DER cursor always yields one element (its
      // `read` returns null only on empty input, and malformed
      // input throws instead), mirroring the reference's
      // `.expect("a non-empty DER cursor must yield one element")`.
      child = children.read(decoder)!;
    } on Asn1Exception catch (error) {
      throw X509ExtensionsError._childStructure(
          error, valueOffset, childOffset);
    }
    if (entries.length == maxX509Extensions) {
      throw X509ExtensionsError(const TooManyExtensions(), childOffset);
    }
    late final X509ExtensionValue extension;
    try {
      extension = decodeX509Extension(decoder, child);
    } on X509ExtensionError catch (error) {
      throw X509ExtensionsError._extension(error, childOffset);
    }
    for (final existing in entries) {
      if (_bytesEqual(
          existing.value.extensionId.encoded, extension.extensionId.encoded)) {
        throw X509ExtensionsError(const DuplicateExtensionId(), childOffset);
      }
    }
    entries.add(_Entry(extension, child.depth + 1));
  }
  if (entries.isEmpty) {
    throw X509ExtensionsError(const ExtensionsEmpty(), valueOffset);
  }
  return X509Extensions._(entries);
}
