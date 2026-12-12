/// Pure CAS02 bytes and content identities, with explicitly bound providers.
///
/// An address supplies neither a filesystem path nor execution authority. The
/// consumer independently chooses the hash provider and narrow storage
/// backend. Direct port of the Python CAS02 core contract
/// (`CAS02-reusable-verified-object-store.md`, Pure contract), keeping the
/// same names, error vocabulary, and verification order so the two lanes
/// stay behavior-identical.
///
/// Two deliberate language translations, both documented here rather than
/// hidden: a missing backend read returns `null` (Dart spells the spec's
/// `KeyError` the way its own maps do), and identifier checks use explicit
/// full-span matching instead of end anchors, so no regex-engine subtlety
/// can admit a trailing newline or partial match.
library;

import 'dart:typed_data';

// ---------------------------------------------------------------------------
// Errors: the closed failure vocabulary.
// ---------------------------------------------------------------------------

/// Marker for typed failures that the facade preserves unchanged.
abstract class CasError implements Exception {
  const CasError(this.message);

  /// Human-readable failure kind. Never carries payload bytes.
  final String message;

  @override
  String toString() => '$runtimeType: $message';
}

/// Invalid address, algorithm, payload type, or provider output.
class InvalidDigest extends CasError {
  const InvalidDigest(super.message);
}

/// The selected backend reported an absent address.
class MissingObject extends CasError {
  MissingObject(this.address)
      : super('object missing: ${address.algorithm}:${address.hex}');

  /// The address that was not found.
  final Digest address;
}

/// Stored bytes violate the address or the exact-content obligation.
class CorruptObject extends CasError {
  CorruptObject(this.address)
      : super('object corrupt: ${address.algorithm}:${address.hex}');

  /// The address whose bytes failed verification.
  final Digest address;
}

/// A provider operation failed, retaining its original cause.
class BackendError extends CasError {
  BackendError(super.message, {this.cause});

  /// The underlying failure, if the provider supplied one.
  final Object? cause;
}

/// The explicit size bound of a selected backend was exceeded.
class ObjectTooLarge extends CasError {
  ObjectTooLarge(this.size, this.limit)
      : super('object size $size exceeds backend limit $limit');

  /// The rejected size in bytes.
  final int size;

  /// The backend's bound in bytes.
  final int limit;
}

// ---------------------------------------------------------------------------
// Identifiers: exact matching without end-anchor subtleties.
// ---------------------------------------------------------------------------

/// Canonical algorithm identifier body: `[a-z][a-z0-9_-]{0,31}`.
final RegExp _nameBody = RegExp(r'[a-z][a-z0-9_-]{0,31}');

/// Canonical lowercase hex digit run (length checked separately).
final RegExp _hexBody = RegExp(r'[0-9a-f]+');

/// True only when [pattern] matches the whole of [text].
bool _fullMatch(RegExp pattern, String text) {
  final match = pattern.firstMatch(text);
  return match != null && match.start == 0 && match.end == text.length;
}

void _checkAlgorithmName(String name) {
  if (!_fullMatch(_nameBody, name)) {
    throw InvalidDigest('algorithm must be a canonical lowercase identifier');
  }
}

/// Lowercase hex encode. Hand-rolled: `dart:convert` ships no hex codec,
/// and depending on one for two lines would trade a vendored wheel for a
/// supply-chain entry.
String _toHex(Uint8List value) {
  const digits = '0123456789abcdef';
  final out = StringBuffer();
  for (final byte in value) {
    out.write(digits[(byte >> 4) & 0xF]);
    out.write(digits[byte & 0xF]);
  }
  return out.toString();
}

/// Decode validated lowercase hex; callers check shape first.
Uint8List _fromHex(String text) {
  final out = Uint8List(text.length ~/ 2);
  for (var i = 0; i < out.length; i++) {
    out[i] = _nibble(text.codeUnitAt(2 * i)) * 16 +
        _nibble(text.codeUnitAt(2 * i + 1));
  }
  return out;
}

int _nibble(int code) => code <= 0x39 ? code - 0x30 : code - 0x61 + 10;

// ---------------------------------------------------------------------------
// Digest: an immutable algorithm-qualified address.
// ---------------------------------------------------------------------------

/// An immutable algorithm-qualified digest, never an authority grant.
///
/// The value bytes are copied on construction, so later mutation of the
/// caller's buffer cannot move an address out from under a stored key.
class Digest {
  Digest(this.algorithm, Uint8List value)
      : _value = Uint8List.fromList(value) {
    _checkAlgorithmName(algorithm);
    if (value.isEmpty || value.length > 64) {
      throw InvalidDigest('digest must contain 1 through 64 immutable bytes');
    }
  }

  /// Canonical algorithm identifier, e.g. `sha256`.
  final String algorithm;

  final Uint8List _value;

  /// A copy of the digest bytes. Copies keep the address immutable even
  /// though [Uint8List] itself is a mutable buffer.
  Uint8List get value => Uint8List.fromList(_value);

  /// Byte length without copying.
  int get length => _value.length;

  /// Canonical lowercase hexadecimal representation.
  String get hex => _toHex(_value);

  /// Parse canonical lowercase hex. Rejects uppercase, odd-length,
  /// overlong, and partial encodings instead of repairing them.
  factory Digest.fromHex(String algorithm, String text) {
    if (text.length < 2 ||
        text.length > 128 ||
        text.length.isOdd ||
        !_fullMatch(_hexBody, text)) {
      throw InvalidDigest('digest encoding must be canonical lowercase hex');
    }
    return Digest(algorithm, _fromHex(text));
  }

  @override
  bool operator ==(Object other) {
    if (identical(this, other)) return true;
    return other is Digest &&
        algorithm == other.algorithm &&
        _equalBytes(_value, other._value);
  }

  @override
  int get hashCode => Object.hash(algorithm, Object.hashAll(_value));

  static bool _equalBytes(Uint8List a, Uint8List b) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (a[i] != b[i]) return false;
    }
    return true;
  }
}

// ---------------------------------------------------------------------------
// HashAlgorithm: an explicitly injected, immutable algorithm description.
// ---------------------------------------------------------------------------

/// Signature of an injected hash function: exact bytes in, digest bytes out.
typedef HashBytes = Uint8List Function(Uint8List);

/// An explicit provider required to be deterministic and pure.
///
/// No algorithm or host provider is selected implicitly. Hash collision
/// resistance is an assumption of the selected algorithm, not something
/// the store proves.
class HashAlgorithm {
  HashAlgorithm({
    required this.name,
    required this.digestSize,
    required this.hashBytes,
  }) {
    _checkAlgorithmName(name);
    if (digestSize < 1 || digestSize > 64) {
      throw InvalidDigest('digest size must be an integer from 1 through 64');
    }
  }

  /// Canonical algorithm identifier.
  final String name;

  /// Expected digest length in bytes, 1 through 64.
  final int digestSize;

  /// The injected hash function.
  final HashBytes hashBytes;

  /// Hash opaque immutable bytes and validate the provider result.
  Digest digest(Uint8List data) {
    late final Uint8List value;
    try {
      value = hashBytes(data);
    } catch (error) {
      throw InvalidDigest('hash provider failed');
    }
    if (value.length != digestSize) {
      throw InvalidDigest('hash provider returned the wrong size');
    }
    return Digest(name, value);
  }

  /// Reject selection mismatches before any backend operation.
  void validate(Digest address) {
    if (address.algorithm != name || address.length != digestSize) {
      throw InvalidDigest('address does not match the selected hash algorithm');
    }
  }
}

// ---------------------------------------------------------------------------
// ObjectBackend: the complete authority the facade accepts.
// ---------------------------------------------------------------------------

/// The narrow storage protocol: no path, list, delete, clock, environment,
/// network, process, or native-file API.
///
/// Missing reads return `null` (Dart's spelling of the spec's missing-key
/// result). Insertion returns actual stored bytes and never replaces an
/// addressed object. Backends supply persistence semantics; they do not
/// acquire permissions by implementing this interface.
abstract class ObjectBackend {
  /// Return bytes, or `null` for absence.
  Uint8List? read(Digest address);

  /// Return actual new/existing bytes without replacing the object.
  Uint8List putIfAbsent(Digest address, Uint8List data);
}

// ---------------------------------------------------------------------------
// VerifiedCAS: content verification over one backend and algorithm.
// ---------------------------------------------------------------------------

/// Content verification over one explicitly chosen backend and algorithm.
class VerifiedCAS {
  VerifiedCAS(this.backend, this.algorithm);

  /// The bound storage backend.
  final ObjectBackend backend;

  /// The bound hash algorithm.
  final HashAlgorithm algorithm;

  Uint8List _verified(Digest address, Uint8List data) {
    if (algorithm.digest(data) != address) {
      throw CorruptObject(address);
    }
    return data;
  }

  static bool _sameBytes(Uint8List a, Uint8List b) =>
      Digest._equalBytes(a, b);

  /// Verify new and existing stored bytes, including collision cases.
  Digest put(Uint8List data) {
    final address = algorithm.digest(data);
    late final Uint8List stored;
    try {
      stored = backend.putIfAbsent(address, data);
    } on CasError {
      rethrow;
    } catch (error) {
      throw BackendError('object insertion failed', cause: error);
    }
    _verified(address, stored);
    if (!_sameBytes(stored, data)) {
      throw CorruptObject(address);
    }
    return address;
  }

  /// Check selection before delegation and verify every returned byte.
  Uint8List get(Digest address) {
    algorithm.validate(address);
    late final Uint8List? data;
    try {
      data = backend.read(address);
    } on CasError {
      rethrow;
    } catch (error) {
      throw BackendError('object read failed', cause: error);
    }
    if (data == null) {
      throw MissingObject(address);
    }
    return _verified(address, data);
  }
}
