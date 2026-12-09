/// Property tests for
/// `coding_adventures_http1_chunk_data_frame`, using the in-lane
/// `pbt` package: frame splitting, error determinism, check
/// ordering, and redaction — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_chunk_data_frame/http1_chunk_data_frame.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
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

void main() {
  group('properties', () {
    test('valid frames split input exactly', () {
      final gen = Gen.tuple2(
        Gen.list(1, 32, Gen.integer(BigInt.zero, BigInt.from(255))),
        Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255))),
      );
      _check(
        'split',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(6601),
          PbtOptions(numTests: 300, seed: BigInt.from(6601)),
          (rng) => gen.sample(rng),
          (t) {
            final data = [for (final b in t.$1) b.toInt()];
            final tail = [for (final b in t.$2) b.toInt()];
            final input = Uint8List.fromList([...data, 0x0D, 0x0A, ...tail]);
            final frame = decodeHttp1ChunkDataFrame(
                input, data.length, Http1ChunkDataFrameLimits(1024));
            return _bytesEqual(frame.chunkData, Uint8List.fromList(data)) &&
                frame.encodedFrame.length == data.length + 2 &&
                _bytesEqual(frame.remainder, Uint8List.fromList(tail));
          },
        ),
      );
    });

    test('decode outcomes are deterministic', () {
      final gen = Gen.tuple2(
        Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255))),
        Gen.integer(BigInt.zero, BigInt.from(24)),
      );
      _check(
        'determinism',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(6602),
          PbtOptions(numTests: 300, seed: BigInt.from(6602)),
          (rng) => gen.sample(rng),
          (t) {
            final input = Uint8List.fromList([for (final b in t.$1) b.toInt()]);
            final size = t.$2.toInt();
            Object? run() {
              try {
                final f = decodeHttp1ChunkDataFrame(
                    input, size, Http1ChunkDataFrameLimits(1024));
                return f.toString();
              } on Http1ChunkDataFrameError catch (e) {
                return e;
              }
            }

            final a = run();
            final b = run();
            return a == b;
          },
        ),
      );
    });

    test('terminal size wins over every other failure', () {
      final gen = Gen.tuple2(
        Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(255))),
        Gen.integer(BigInt.from(1), BigInt.from(8)),
      );
      _check(
        'terminal-first',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(6603),
          PbtOptions(numTests: 300, seed: BigInt.from(6603)),
          (rng) => gen.sample(rng),
          (t) {
            final input = Uint8List.fromList([for (final b in t.$1) b.toInt()]);
            try {
              decodeHttp1ChunkDataFrame(
                  input, 0, Http1ChunkDataFrameLimits(t.$2.toInt()));
            } on Http1ChunkDataFrameError catch (e) {
              return e == const TerminalChunkRequiresSeparateParsing();
            }
            return false;
          },
        ),
      );
    });

    test('rendering never echoes payload bytes', () {
      final gen = Gen.tuple2(
        Gen.list(1, 16, Gen.integer(BigInt.from(32), BigInt.from(126))),
        Gen.list(0, 8, Gen.integer(BigInt.from(32), BigInt.from(126))),
      );
      _check(
        'redacted',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(6604),
          PbtOptions(numTests: 300, seed: BigInt.from(6604)),
          (rng) => gen.sample(rng),
          (t) {
            final data =
                String.fromCharCodes([for (final b in t.$1) b.toInt()]);
            final tail =
                String.fromCharCodes([for (final b in t.$2) b.toInt()]);
            final input = Uint8List.fromList(
                [...data.codeUnits, 0x0D, 0x0A, ...tail.codeUnits]);
            final frame = decodeHttp1ChunkDataFrame(
                input, data.length, Http1ChunkDataFrameLimits(1024));
            // The rendering is fully determined by the byte count:
            // no payload byte can leak through (a contains/!contains
            // check would false-positive on coincidental
            // single-character matches).
            return frame.toString() ==
                'Http1ChunkDataFrame { chunk_bytes: ${data.length}, '
                    'chunk_data: "[REDACTED]", encoded_frame: "[REDACTED]", '
                    'remainder: "[REDACTED]" }';
          },
        ),
      );
    });
  });
}
