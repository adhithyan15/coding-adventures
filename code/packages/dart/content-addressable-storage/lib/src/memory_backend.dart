/// Explicit per-instance in-memory CAS02 backend; no host authority.
library;

import 'dart:typed_data';

import 'core.dart';

/// An opaque map that never replaces an addressed object.
///
/// Bytes are copied on the way in and on the way out: unlike Python's
/// immutable `bytes`, Dart's [Uint8List] is mutable, so sharing the
/// caller's buffer would let later mutation corrupt stored objects.
class MemoryBackend implements ObjectBackend {
  final Map<Digest, Uint8List> _objects = <Digest, Uint8List>{};

  @override
  Uint8List? read(Digest address) {
    final found = _objects[address];
    return found == null ? null : Uint8List.fromList(found);
  }

  @override
  Uint8List putIfAbsent(Digest address, Uint8List data) {
    _objects.putIfAbsent(address, () => Uint8List.fromList(data));
    return Uint8List.fromList(_objects[address]!);
  }
}
