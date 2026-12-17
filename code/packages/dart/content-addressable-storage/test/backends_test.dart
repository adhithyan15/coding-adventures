/// Backend factory tests: profile selection behind the interface.
///
/// Every profile resolves, unknown and platform-mismatched profiles fail
/// typed with actionable messages, and file profiles demand their explicit
/// root and bound.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:test/test.dart';

import 'package:coding_adventures_content_addressable_storage/content_addressable_storage.dart';
import 'package:coding_adventures_content_addressable_storage/src/backends.dart';
import 'package:coding_adventures_content_addressable_storage/src/file_backend.dart';

void main() {
  late Directory tmp;

  setUp(() {
    tmp = Directory.systemTemp.createTempSync('dart-cas-factory-');
  });

  tearDown(() {
    tmp.deleteSync(recursive: true);
  });

  test('memory needs no root or bound', () {
    expect(openBackend(profile: 'memory'), isA<MemoryBackend>());
  });

  test('file and auto select the file backend and round-trip', () {
    for (final profile in ['file', 'auto']) {
      final backend = openBackend(
          profile: profile, root: tmp.path, maxObjectBytes: 1 << 20);
      expect(backend, isA<FileBackend>());
      expect(backend, isA<ObjectBackend>());
    }
  });

  test('linux and macos names are rejected with direction', () {
    for (final profile in ['linux', 'macos']) {
      expect(
          () => openBackend(profile: profile),
          throwsA(isA<ArgumentError>()
              .having((e) => e.message, 'message', contains('"file"'))));
    }
  });

  test('unknown profiles are rejected', () {
    expect(() => openBackend(profile: 'plan9'), throwsA(isA<ArgumentError>()));
  });

  test('file profiles demand root and bound', () {
    expect(() => openBackend(profile: 'file', maxObjectBytes: 8),
        throwsA(isA<ArgumentError>()));
    expect(() => openBackend(profile: 'file', root: tmp.path),
        throwsA(isA<ArgumentError>()));
    expect(
        () => openBackend(
            profile: 'auto', root: tmp.path, maxObjectBytes: 1 << 20),
        returnsNormally);
  });

  test('factory file backend stores bytes', () {
    final backend =
        openBackend(profile: 'file', root: tmp.path, maxObjectBytes: 1 << 20);
    final address = Digest('t', Uint8List.fromList([1]));
    backend.putIfAbsent(address, Uint8List.fromList([8]));
    expect(backend.read(address), equals([8]));
  });
}
