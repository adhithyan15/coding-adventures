import 'dart:io';

import 'package:coding_adventures_huffman_tree/huffman_tree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

T _expectThrows<T extends Object>(void Function() body) {
  try {
    body();
  } on T catch (err) {
    return err;
  }
  throw BootstrapAssertionError('expected $T to be thrown');
}

void _expectLeavesEqual(List<(int, String)> actual, List<(int, String)> expected) {
  expect(actual.length).toBe(expected.length);
  for (var i = 0; i < actual.length; i++) {
    expect(actual[i].$1).toBe(expected[i].$1);
    expect(actual[i].$2).toBe(expected[i].$2);
  }
}

Future<void> main(List<String> args) async {
  final singleTree = HuffmanTree.build(<(int, int)>[(65, 5)]);
  final aaabbcTree = HuffmanTree.build(<(int, int)>[(65, 3), (66, 2), (67, 1)]);

  final suite = Suite()
    ..add('validation/rejects-empty-weights', (ctx) {
      final err = _expectThrows<ArgumentError>(
        () => HuffmanTree.build(<(int, int)>[]),
      );
      expect(err.message).toBe('weights must not be empty');
      return const Pass();
    })
    ..add('validation/rejects-non-positive-frequencies', (ctx) {
      final err = _expectThrows<ArgumentError>(
        () => HuffmanTree.build(<(int, int)>[(42, 0)]),
      );
      expect(err.message.toString()).toContain('symbol=42, freq=0');
      return const Pass();
    })
    ..add('validation/rejects-duplicate-symbols', (ctx) {
      final err = _expectThrows<ArgumentError>(
        () => HuffmanTree.build(<(int, int)>[(65, 2), (65, 1)]),
      );
      expect(err.message.toString()).toContain('symbol 65 appears more than once');
      return const Pass();
    })
    ..add('single-symbol/inspection-values', (ctx) {
      expect(singleTree.symbolCount()).toBe(1);
      expect(singleTree.weight()).toBe(5);
      expect(singleTree.depth()).toBe(0);
      expect(singleTree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('single-symbol/walk-and-canonical-tables', (ctx) {
      expect(singleTree.codeTable()).toEqual(<int, String>{65: '0'});
      expect(singleTree.canonicalCodeTable()).toEqual(<int, String>{65: '0'});
      expect(singleTree.codeFor(65)).toBe('0');
      expect(singleTree.codeFor(99)).toBeNull();
      return const Pass();
    })
    ..add('single-symbol/decodes-repeated-and-empty', (ctx) {
      expect(singleTree.decodeAll('000', 3)).toEqual(<int>[65, 65, 65]);
      expect(singleTree.decodeAll('', 1)).toEqual(<int>[65]);
      return const Pass();
    })
    ..add('single-symbol/in-order-leaves', (ctx) {
      _expectLeavesEqual(singleTree.leaves(), <(int, String)>[(65, '0')]);
      return const Pass();
    })
    ..add('nodes/leaf-and-internal-equality-and-text', (ctx) {
      const left = Leaf(65, 3);
      const right = Leaf(66, 2);
      const internalA = Internal(left: left, right: right, weight: 5, order: 7);
      const internalB = Internal(left: left, right: right, weight: 5, order: 7);

      expect(left == const Leaf(65, 3)).toBeTruthy();
      expect(left.hashCode).toBe(const Leaf(65, 3).hashCode);
      expect(left.toString()).toBe('Leaf(symbol: 65, weight: 3)');
      expect(internalA == internalB).toBeTruthy();
      expect(internalA.hashCode).toBe(internalB.hashCode);
      expect(internalA.toString()).toBe(
        'Internal(weight: 5, order: 7, left: Leaf(symbol: 65, weight: 3), right: Leaf(symbol: 66, weight: 2))',
      );
      return const Pass();
    })
    ..add('aaabbc/deterministic-walk-table', (ctx) {
      expect(aaabbcTree.symbolCount()).toBe(3);
      expect(aaabbcTree.weight()).toBe(6);
      expect(aaabbcTree.depth()).toBe(2);
      expect(aaabbcTree.codeTable())
          .toEqual(<int, String>{65: '0', 67: '10', 66: '11'});
      expect(aaabbcTree.codeFor(67)).toBe('10');
      expect(aaabbcTree.codeFor(66)).toBe('11');
      expect(aaabbcTree.codeFor(99)).toBeNull();
      return const Pass();
    })
    ..add('aaabbc/canonical-table', (ctx) {
      expect(aaabbcTree.canonicalCodeTable()).toEqual(<int, String>{
        65: '0',
        66: '10',
        67: '11',
      });
      return const Pass();
    })
    ..add('aaabbc/decode-sequence-and-exhausted', (ctx) {
      expect(aaabbcTree.decodeAll('001011', 4)).toEqual(<int>[65, 65, 67, 66]);
      final err = _expectThrows<FormatException>(
        () => aaabbcTree.decodeAll('1', 1),
      );
      expect(err.message).toContain('Bit stream exhausted');
      return const Pass();
    })
    ..add('aaabbc/leaves-and-validity', (ctx) {
      _expectLeavesEqual(
        aaabbcTree.leaves(),
        <(int, String)>[(65, '0'), (67, '10'), (66, '11')],
      );
      expect(aaabbcTree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('tie-breaking/prefers-leaves-over-internal', (ctx) {
      final tree = HuffmanTree.build(<(int, int)>[(65, 1), (66, 1), (67, 2)]);
      expect(tree.codeTable())
          .toEqual(<int, String>{67: '0', 65: '10', 66: '11'});
      return const Pass();
    })
    ..add('tie-breaking/prefers-lower-symbols', (ctx) {
      final tree = HuffmanTree.build(<(int, int)>[(66, 1), (65, 1)]);
      expect(tree.codeFor(65)).toBe('0');
      expect(tree.codeFor(66)).toBe('1');
      return const Pass();
    })
    ..add('tie-breaking/fifo-order-for-internal-nodes', (ctx) {
      final tree = HuffmanTree.build(<(int, int)>[
        (65, 1),
        (66, 1),
        (67, 1),
        (68, 1),
      ]);
      expect(tree.codeTable()).toEqual(<int, String>{
        65: '00',
        66: '01',
        67: '10',
        68: '11',
      });
      expect(tree.canonicalCodeTable()).toEqual(tree.codeTable());
      return const Pass();
    })
    ..add('round-trip/prefix-free-and-decode-all', (ctx) {
      final tree = HuffmanTree.build(<(int, int)>[
        (65, 15),
        (66, 7),
        (67, 6),
        (68, 6),
        (69, 5),
      ]);
      final table = tree.codeTable();
      final codes = table.values.toList();

      for (var left = 0; left < codes.length; left += 1) {
        for (var right = 0; right < codes.length; right += 1) {
          if (left == right) {
            continue;
          }
          expect(codes[right].startsWith(codes[left])).toBeFalsy();
        }
      }

      final message = <int>[65, 65, 66, 67, 69];
      final bits = message.map((symbol) => table[symbol]!).join();
      expect(tree.decodeAll(bits, message.length)).toEqual(message);
      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('validation/decode-all-rejects-non-binary-chars', (ctx) {
      final tree = HuffmanTree.build(<(int, int)>[(65, 2), (66, 1)]);
      final err = _expectThrows<FormatException>(() => tree.decodeAll('2', 1));
      expect(err.message).toContain('must contain only 0 and 1');
      return const Pass();
    })
    ..add('validation/decode-all-rejects-negative-counts', (ctx) {
      final tree = HuffmanTree.build(<(int, int)>[(65, 1)]);
      final err = _expectThrows<RangeError>(() => tree.decodeAll('0', -1));
      expect(err.message.toString()).toContain('Must be non-negative');
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
