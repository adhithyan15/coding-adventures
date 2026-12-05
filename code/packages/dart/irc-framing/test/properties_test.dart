/// Property tests for the irc-framing lane over the in-lane `pbt`
/// package: chunking invariance, buffer bounds, and reset laws.
/// Fixed seeds.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_irc_framing/irc_framing.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

bool framesEqual(List<Uint8List> a, List<Uint8List> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i].length != b[i].length) return false;
    for (var j = 0; j < a[i].length; j++) {
      if (a[i][j] != b[i][j]) return false;
    }
  }
  return true;
}

/// Random short message streams: legal lines, bare LFs, stray CRs.
Gen<Uint8List> streamGen() => Gen((rng) {
      final pieces = <int>[];
      final lines = rng.bounded(6);
      for (var i = 0; i < lines; i++) {
        final len = rng.bounded(20);
        for (var j = 0; j < len; j++) {
          pieces.add(32 + rng.bounded(95));
        }
        switch (rng.bounded(4)) {
          case 0:
            pieces.addAll([13, 10]);
          case 1:
            pieces.add(10);
          case 2:
            pieces.add(13);
          default:
            break;
        }
      }
      // Possibly an unterminated tail.
      if (rng.bounded(2) == 0) {
        final len = rng.bounded(10);
        for (var j = 0; j < len; j++) {
          pieces.add(32 + rng.bounded(95));
        }
      }
      return Uint8List.fromList(pieces);
    });

List<Uint8List> feedAll(Framer f, Uint8List data, List<int> splits) {
  var start = 0;
  final all = <Uint8List>[];
  final cuts = [...splits, data.length];
  for (final cut in cuts) {
    final end = cut.clamp(0, data.length);
    if (end < start) continue;
    f.feed(data.sublist(start, end));
    start = end;
  }
  all.addAll(f.frames());
  return all;
}

void main() {
  group('properties', () {
    test('chunking does not change frames', () {
      check(
        'chunk-invariance',
        checkProperty<Uint8List>(
          BigInt.from(901),
          PbtOptions(numTests: 300, seed: BigInt.from(901)),
          (rng) => streamGen().sample(rng),
          (data) {
            final whole = feedAll(Framer(), data, const []);
            // Byte-at-a-time.
            final ticks = <int>[];
            for (var i = 1; i < data.length; i++) {
              ticks.add(i);
            }
            final bytewise = feedAll(Framer(), data, ticks);
            if (!framesEqual(whole, bytewise)) return false;
            // One mid split.
            final mid = feedAll(Framer(), data, [data.length ~/ 2]);
            return framesEqual(whole, mid);
          },
        ),
      );
    });

    test('lf-free feeds never exceed the pending cap', () {
      check(
        'pending-cap',
        checkProperty<BigInt>(
          BigInt.from(902),
          PbtOptions(numTests: 100, seed: BigInt.from(902)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(3000)).sample(rng),
          (n) {
            final f = Framer();
            final chunk =
                Uint8List.fromList(List<int>.filled(100, 65)); // no LF
            final reps = n.toInt() ~/ 100 + 1;
            for (var i = 0; i < reps; i++) {
              f.feed(chunk);
              if (f.bufferSize() > 512) return false;
            }
            return f.frames().isEmpty;
          },
        ),
      );
    });

    test('empty feed is a no-op', () {
      check(
        'empty-noop',
        checkProperty<Uint8List>(
          BigInt.from(903),
          PbtOptions(numTests: 200, seed: BigInt.from(903)),
          (rng) => streamGen().sample(rng),
          (data) {
            final f = Framer();
            f.feed(data);
            final beforeSize = f.bufferSize();
            f.feed(Uint8List(0));
            if (f.bufferSize() != beforeSize) return false;
            f.frames();
            final sizeAfterDrain = f.bufferSize();
            f.feed(Uint8List(0));
            if (f.bufferSize() != sizeAfterDrain) return false;
            // Nothing new arrived, so the second drain is empty.
            return f.frames().isEmpty;
          },
        ),
      );
    });

    test('reset restores a fresh framer', () {
      check(
        'reset-law',
        checkProperty<Uint8List>(
          BigInt.from(904),
          PbtOptions(numTests: 200, seed: BigInt.from(904)),
          (rng) => streamGen().sample(rng),
          (data) {
            final f = Framer();
            f.feed(data);
            f.reset();
            if (f.bufferSize() != 0) return false;
            if (f.frames().isNotEmpty) return false;
            // Behaves as fresh on the same suffix.
            final g = Framer();
            f.feed(data);
            g.feed(data);
            return framesEqual(f.frames(), g.frames()) &&
                f.bufferSize() == g.bufferSize();
          },
        ),
      );
    });

    test('legal lines round-trip through join', () {
      check(
        'round-trip',
        checkProperty<BigInt>(
          BigInt.from(905),
          PbtOptions(numTests: 200, seed: BigInt.from(905)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(10)).sample(rng),
          (n) {
            final lines = <String>[];
            for (var i = 0; i < n.toInt(); i++) {
              lines.add('MSG $i ok');
            }
            final wire =
                utf8.encode(lines.isEmpty ? '' : '${lines.join('\r\n')}\r\n');
            final f = Framer();
            f.feed(Uint8List.fromList(wire));
            final frames = f.frames();
            if (frames.length != lines.length) return false;
            for (var i = 0; i < lines.length; i++) {
              if (utf8.decode(frames[i]) != lines[i]) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
