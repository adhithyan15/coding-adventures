/// MemoryBackend tests: protocol shape, no-replace rule, and buffer hygiene.
///
/// Dart buffers are mutable where Python's are not, so these tests pin the
/// defensive copies as behavior: what the caller mutates after the call
/// must never move stored bytes.
library;

import 'dart:typed_data';

import 'package:test/test.dart';

import 'package:coding_adventures_content_addressable_storage/content_addressable_storage.dart';

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  Digest address(List<int> values) => Digest('t', _bytes(values));

  test('absent reads are null', () {
    expect(MemoryBackend().read(address([1])), isNull);
  });

  test('put then read round-trips', () {
    final backend = MemoryBackend();
    final at = address([1, 2]);
    backend.putIfAbsent(at, _bytes([9, 9]));
    expect(backend.read(at), equals([9, 9]));
  });

  test('insertion never replaces', () {
    final backend = MemoryBackend();
    final at = address([1, 2]);
    expect(backend.putIfAbsent(at, _bytes([1])), equals([1]));
    expect(backend.putIfAbsent(at, _bytes([2])), equals([1]));
    expect(backend.read(at), equals([1]));
  });

  test('stored bytes survive caller mutation both ways', () {
    final backend = MemoryBackend();
    final at = address([1, 2]);
    final input = _bytes([5, 6]);
    backend.putIfAbsent(at, input);
    input[0] = 0;
    expect(backend.read(at), equals([5, 6]));
    backend.read(at)![0] = 0;
    expect(backend.read(at), equals([5, 6]));
  });

  test('putIfAbsent return is a copy, not the stored buffer', () {
    final backend = MemoryBackend();
    final at = address([1, 2]);
    backend.putIfAbsent(at, _bytes([4, 5]))[0] = 0;
    expect(backend.read(at), equals([4, 5]));
  });

  test('implements the narrow protocol', () {
    expect(MemoryBackend(), isA<ObjectBackend>());
  });
}
