/// Property tests for the rope lane over the in-lane `pbt` package:
/// every rope mirrors a plain-string model through edit scripts.
/// Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rope/rope.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _alphabet = ['a', 'b', 'c', 'é', '😀', ' ', 'xy'];

Gen<String> textGen(int maxPieces) => Gen((rng) {
      final sb = StringBuffer();
      final n = rng.bounded(maxPieces + 1);
      for (var i = 0; i < n; i++) {
        sb.write(_alphabet[rng.bounded(_alphabet.length)]);
      }
      return sb.toString();
    });

void main() {
  group('properties', () {
    test('text and length track the model', () {
      check(
        'model-text',
        checkProperty<String>(
          BigInt.from(1101),
          PbtOptions(numTests: 300, seed: BigInt.from(1101)),
          (rng) => textGen(12).sample(rng),
          (text) {
            final rope = ropeFromString(text);
            return ropeToString(rope) == text &&
                rope.length == text.runes.length &&
                length(rope) == text.runes.length &&
                rope.isEmpty == text.isEmpty;
          },
        ),
      );
    });

    test('index and substring match rune ops', () {
      check(
        'index-oracle',
        checkProperty<String>(
          BigInt.from(1102),
          PbtOptions(numTests: 300, seed: BigInt.from(1102)),
          (rng) => textGen(12).sample(rng),
          (text) {
            final rope = ropeFromString(text);
            final runes = text.runes.toList();
            for (var i = 0; i < runes.length; i++) {
              if (rope.index(i) != String.fromCharCode(runes[i])) {
                return false;
              }
            }
            if (rope.index(runes.length) != null) return false;
            for (var a = 0; a <= runes.length; a++) {
              for (var b = 0; b <= runes.length; b++) {
                final want =
                    a >= b ? '' : String.fromCharCodes(runes.sublist(a, b));
                if (rope.substring(a, b) != want) return false;
                if (substring(rope, a, b) != want) return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('split parts rejoin', () {
      check(
        'split-law',
        checkProperty<String>(
          BigInt.from(1103),
          PbtOptions(numTests: 300, seed: BigInt.from(1103)),
          (rng) => textGen(12).sample(rng),
          (text) {
            final rope = ropeFromString(text);
            final n = text.runes.length;
            for (var i = 0; i <= n + 1; i++) {
              final parts = split(rope, i);
              final want = i.clamp(0, n);
              if (ropeToString(parts.$1) !=
                  String.fromCharCodes(text.runes.toList().sublist(0, want))) {
                return false;
              }
              if (ropeToString(parts.$2) !=
                  String.fromCharCodes(text.runes.toList().sublist(want))) {
                return false;
              }
              if (ropeToString(concat(parts.$1, parts.$2)) != text) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('insert then delete round-trips', () {
      check(
        'edit-law',
        checkProperty<String>(
          BigInt.from(1104),
          PbtOptions(numTests: 300, seed: BigInt.from(1104)),
          (rng) => textGen(10).sample(rng),
          (text) {
            final rope = ropeFromString(text);
            final runes = text.runes.toList();
            for (var at = 0; at <= runes.length; at++) {
              final inserted = insert(rope, at, 'Qé');
              if (ropeToString(inserted) !=
                  String.fromCharCodes([
                    ...runes.sublist(0, at),
                    ...'Qé'.runes,
                    ...runes.sublist(at),
                  ])) {
                return false;
              }
              final restored = delete(inserted, at, 2);
              if (ropeToString(restored) != text) return false;
              if (restored.length != text.runes.length) return false;
            }
            return true;
          },
        ),
      );
    });

    test('rebalance preserves text and balances', () {
      check(
        'rebalance-law',
        checkProperty<String>(
          BigInt.from(1105),
          PbtOptions(numTests: 300, seed: BigInt.from(1105)),
          (rng) => textGen(16).sample(rng),
          (text) {
            // Build a degenerate left-leaning chain.
            var rope = ropeEmpty();
            for (final rune in text.runes) {
              rope = concat(rope, ropeFromString(String.fromCharCode(rune)));
            }
            final flat = rebalance(rope);
            return ropeToString(flat) == text &&
                flat.length == text.runes.length &&
                flat.isBalanced() &&
                isBalanced(flat);
          },
        ),
      );
    });
  });
}
