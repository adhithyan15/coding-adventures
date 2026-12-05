import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import '../tool/snapshot_codec.dart';

void registerSnapshotCodecTests(Suite suite) {
  suite
    ..add('snapshot-codec/base64-round-trips-every-byte', (ctx) {
      final bytes = Uint8List.fromList(
        List<int>.generate(256, (value) => value),
      );
      final source = renderFixtureSnapshotSource(bytes, chunkSize: 31);
      final chunks = RegExp("'([A-Za-z0-9+/=]*)'")
          .allMatches(source)
          .map((match) => match.group(1)!)
          .toList();

      expect(chunks.isNotEmpty).toBeTruthy();
      expect(base64Decode(chunks.join())).toEqual(bytes);
      expect(decodeFixtureSnapshot(chunks)).toEqual(bytes);
      return const Pass();
    })
    ..add('snapshot-codec/deterministic-source-and-chunk-boundaries', (ctx) {
      const bytes = [0, 0, 255, 1, 2, 3, 4, 5, 6];

      expect(renderFixtureSnapshotSource(bytes, chunkSize: 4))
          .toBe(renderFixtureSnapshotSource(bytes, chunkSize: 4));
      expect(renderFixtureSnapshotSource(bytes, chunkSize: 4))
          .toContain("'AAD/'");
      return const Pass();
    })
    ..add('snapshot-codec/rejects-invalid-chunk-sizes', (ctx) {
      expect(() => renderFixtureSnapshotSource(const [], chunkSize: 0))
          .toThrow(ArgumentError);
      return const Pass();
    });
}

void main(List<String> args) {
  final suite = Suite();
  registerSnapshotCodecTests(suite);
  if (identical(1, 1.0)) {
    final out = StringBuffer();
    final err = StringBuffer();
    final summary = suite.run(out: out, errOut: err);
    if (err.isNotEmpty) {
      print(err.toString());
    }
    print(out.toString());
    if (summary.exitCode != 0) {
      throw StateError('TAP suite failed');
    }
    return;
  }
  runMain(suite, args).then((code) => exitCode = code);
}
