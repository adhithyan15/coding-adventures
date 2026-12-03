// Security regression tests: hostile headers must not drive work or memory.
//
// Each case is a few bytes whose header claims an enormous count or length.
// The Dart port validates headers strictly, so hostile input must be rejected
// with a FormatException promptly (never allocate or loop from the claim).
// Also round-trips every input of length <= 2 and a seeded random sample.
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:coding_adventures_lz77/lz77.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Uint8List _b(List<int> v) => Uint8List.fromList(v);

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    // =========================================================================
    // Hostile headers
    // =========================================================================
    ..add('hostile-headers/max-count-header-only-rejected-promptly', (ctx) {
      _expectThrows<FormatException>(
        () => decompress(_b([255, 255, 255, 255])),
      );
      return const Pass();
    })
    ..add(
      'hostile-headers/count-larger-than-remaining-bytes-rejected-promptly',
      (ctx) {
        final d = _b([255, 255, 255, 255, 0, 0, 0, 104, 0, 0, 0, 105]);
        _expectThrows<FormatException>(() => decompress(d));
        return const Pass();
      },
    )
    ..add('hostile-headers/invalid-offsets-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => decompress(_b([0, 0, 0, 1, 0, 5, 3, 120])),
      );
      _expectThrows<FormatException>(
        () => decompress(_b([0, 0, 0, 1, 0, 0, 3, 120])),
      );
      return const Pass();
    })
    // =========================================================================
    // Round trips
    // =========================================================================
    ..add('round-trips/every-input-of-length-le-2', (ctx) {
      final inputs = <Uint8List>[Uint8List(0)];
      for (var a = 0; a < 256; a++) {
        inputs.add(_b([a]));
        for (var c = 0; c < 256; c++) {
          inputs.add(_b([a, c]));
        }
      }
      for (final d in inputs) {
        expect(decompress(compress(d))).toEqual(d);
      }
      return const Pass();
    })
    ..add('round-trips/seeded-random-sample', (ctx) {
      final rng = Random(0x5EED);
      const alphabets = [2, 4, 16, 256];
      for (var i = 0; i < 300; i++) {
        final d = Uint8List.fromList(
          List.generate(
            3 + rng.nextInt(597),
            (_) => rng.nextInt(alphabets[i % 4]),
          ),
        );
        expect(decompress(compress(d))).toEqual(d);
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
