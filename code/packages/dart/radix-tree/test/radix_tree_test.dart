import 'dart:collection';
import 'dart:io';
import 'dart:math' as math;

import 'package:coding_adventures_radix_tree/radix_tree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

E _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E catch (err) {
    return err;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

void _fail(String message) {
  throw BootstrapAssertionError(message);
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add(
      'security_resilience/class_1_deep_key_stack_overflow_and_key_length_dos',
      (ctx) {
        final tree = RadixTree<int>();

        // Exact ceiling: 65,536 scalars is valid and accepted
        final atCeilingKey = 'a' * maxKeyScalars;
        expect(tree.insert(atCeilingKey, 1)).toBeTruthy();
        expect(tree.search(atCeilingKey)).toEqual(1);
        expect(tree.delete(atCeilingKey)).toBeTruthy();
        expect(tree.isEmpty).toBeTruthy();

        // Over ceiling: 65,537 scalars is rejected across all public methods
        final overCeilingKey = 'a' * (maxKeyScalars + 1);
        final insertErr = _expectThrows<InvalidRadixKeyException>(
          () => tree.insert(overCeilingKey, 1),
        );
        expect(insertErr.message).toEqual(messageKeyTooLong);
        _expectThrows<InvalidRadixKeyException>(
          () => tree.put(overCeilingKey, 1),
        );
        _expectThrows<InvalidRadixKeyException>(
          () => tree.search(overCeilingKey),
        );
        _expectThrows<InvalidRadixKeyException>(
          () => tree.get(overCeilingKey),
        );
        _expectThrows<InvalidRadixKeyException>(
          () => tree.containsKey(overCeilingKey),
        );
        _expectThrows<InvalidRadixKeyException>(() => tree[overCeilingKey]);
        _expectThrows<InvalidRadixKeyException>(
          () => tree[overCeilingKey] = 1,
        );
        _expectThrows<InvalidRadixKeyException>(
          () => tree.delete(overCeilingKey),
        );
        _expectThrows<InvalidRadixKeyException>(
          () => tree.startsWith(overCeilingKey),
        );
        _expectThrows<InvalidRadixKeyException>(
          () => tree.wordsWithPrefix(overCeilingKey),
        );
        _expectThrows<InvalidRadixKeyException>(
          () => tree.keysWithPrefix(overCeilingKey),
        );
        _expectThrows<InvalidRadixKeyException>(
          () => tree.longestPrefixMatch(overCeilingKey),
        );
        _expectThrows<InvalidRadixKeyException>(
          () => tree.longestPrefixOf(overCeilingKey),
        );

        // 50,000-scalar deep key: safe without call stack recursion
        const deepScalarCount = 50000;
        final deepKey = 'z' * deepScalarCount;
        expect(tree.insert(deepKey, 42)).toBeTruthy();
        expect(tree.count).toEqual(1);
        expect(tree.search(deepKey)).toEqual(42);
        expect(tree.containsKey(deepKey)).toBeTruthy();
        expect(tree.startsWith(deepKey.substring(0, 25000))).toBeTruthy();

        final prefixResults = tree.wordsWithPrefix(deepKey.substring(0, 100));
        expect(prefixResults.length).toEqual(1);
        expect(prefixResults.first.key).toEqual(deepKey);
        expect(prefixResults.first.value).toEqual(42);

        final lpm = tree.longestPrefixMatch('${deepKey}_tail');
        expect(lpm).not.toBeNull();
        expect(lpm!.key).toEqual(deepKey);

        expect(tree.delete(deepKey)).toBeTruthy();
        expect(tree.isEmpty).toBeTruthy();
        expect(tree.isValid()).toBeTruthy();
        return const Pass();
      },
    )
    ..add(
      'security_resilience/class_2_surrogate_pair_tearing_and_malformed_utf16',
      (ctx) {
        final tree = RadixTree<int>()..insert('baseline', 10);

        final loneLead = String.fromCharCode(0xd800);
        final loneTrail = String.fromCharCode(0xdc00);
        final reversedPair = String.fromCharCodes([0xdc00, 0xd800]);
        final midSurrogate = 'safe${loneLead}test';
        final trailingSurrogate = 'baseline$loneTrail';

        for (final invalid in [
          loneLead,
          loneTrail,
          reversedPair,
          midSurrogate,
          trailingSurrogate,
        ]) {
          final insertErr = _expectThrows<InvalidRadixKeyException>(
            () => tree.insert(invalid, 99),
          );
          expect(insertErr.message).toEqual(messageInvalidScalar);
          _expectThrows<InvalidRadixKeyException>(() => tree.search(invalid));
          _expectThrows<InvalidRadixKeyException>(
            () => tree.containsKey(invalid),
          );
          _expectThrows<InvalidRadixKeyException>(() => tree[invalid]);
          _expectThrows<InvalidRadixKeyException>(() => tree.delete(invalid));
          _expectThrows<InvalidRadixKeyException>(
            () => tree.startsWith(invalid),
          );
          _expectThrows<InvalidRadixKeyException>(
            () => tree.wordsWithPrefix(invalid),
          );
          _expectThrows<InvalidRadixKeyException>(
            () => tree.longestPrefixMatch(invalid),
          );
        }

        // Verify tree state remained uncorrupted
        expect(tree.count).toEqual(1);
        expect(tree.search('baseline')).toEqual(10);
        expect(tree.isValid()).toBeTruthy();

        // Astral emoji test: 😀 (U+1F600) vs 😁 (U+1F601)
        final emojiTree = RadixTree<String>()
          ..insert('😀', 'grinning')
          ..insert('😁', 'beaming');

        expect(emojiTree.nodeCount()).toEqual(3);
        expect(emojiTree.edgeCount()).toEqual(2);
        expect(emojiTree.search('😀')).toEqual('grinning');
        expect(emojiTree.search('😁')).toEqual('beaming');
        expect(emojiTree.isValid()).toBeTruthy();

        // Strict Unicode scalar ordering: 'a' < 'e\u0301' < '\u00E9' < '\u{1F600}'
        final orderedTree = RadixTree<int>()
          ..insert('😀', 4)
          ..insert('\u00e9', 3)
          ..insert('e\u0301', 2)
          ..insert('a', 1);

        expect(orderedTree.keys).toEqual(['a', 'e\u0301', '\u00e9', '😀']);
        return const Pass();
      },
    )
    ..add(
      'security_resilience/class_3_compression_and_recompression_integrity',
      (ctx) {
        final tree = RadixTree<int>()
          ..insert('search', 1)
          ..insert('searcher', 2)
          ..insert('searching', 3);

        expect(tree.nodeCount()).toEqual(4);
        expect(tree.edgeCount()).toEqual(3);
        expect(tree.isValid()).toBeTruthy();

        expect(tree.delete('searching')).toBeTruthy();
        expect(tree.nodeCount()).toEqual(3);
        expect(tree.edgeCount()).toEqual(2);
        expect(tree.isValid()).toBeTruthy();

        expect(tree.delete('search')).toBeTruthy();
        expect(tree.nodeCount()).toEqual(2);
        expect(tree.edgeCount()).toEqual(1);
        expect(tree.search('searcher')).toEqual(2);
        expect(tree.isValid()).toBeTruthy();

        expect(tree.delete('searcher')).toBeTruthy();
        expect(tree.nodeCount()).toEqual(1);
        expect(tree.edgeCount()).toEqual(0);
        expect(tree.isEmpty).toBeTruthy();
        expect(tree.isValid()).toBeTruthy();

        // Cascading multi-level merge-back test
        final cascade = RadixTree<int>()
          ..insert('alpha/beta/gamma/one', 1)
          ..insert('alpha/beta/gamma/two', 2);
        expect(cascade.nodeCount()).toEqual(4);
        expect(cascade.edgeCount()).toEqual(3);

        expect(cascade.delete('alpha/beta/gamma/two')).toBeTruthy();
        expect(cascade.nodeCount()).toEqual(2);
        expect(cascade.edgeCount()).toEqual(1);
        expect(cascade.search('alpha/beta/gamma/one')).toEqual(1);
        expect(cascade.isValid()).toBeTruthy();
        return const Pass();
      },
    )
    ..add(
      'security_resilience/class_4_nullable_value_ambiguity_and_isolation',
      (ctx) {
        final tree = RadixTree<String?>()
          ..insert('explicitNull', null)
          ..insert('validValue', 'present');

        expect(tree.containsKey('explicitNull')).toBeTruthy();
        expect(tree.search('explicitNull')).toBeNull();
        expect(tree['explicitNull']).toBeNull();

        expect(tree.containsKey('missingKey')).toBeFalsy();
        expect(tree.search('missingKey')).toBeNull();
        _expectThrows<RadixKeyNotFoundException>(() => tree['missingKey']);

        // Mutation isolation on returned snapshots
        final keys = tree.keys;
        _expectThrows<UnsupportedError>(() => (keys as dynamic).add('tamper'));

        final entries = tree.entries;
        _expectThrows<UnsupportedError>(
          () => (entries as dynamic).add(const RadixEntry('tamper', null)),
        );

        final prefixWords = tree.wordsWithPrefix('exp');
        _expectThrows<UnsupportedError>(() => (prefixWords as dynamic).clear());

        final prefixKeys = tree.keysWithPrefix('exp');
        _expectThrows<UnsupportedError>(() => (prefixKeys as dynamic).clear());

        final map = tree.toMap();
        _expectThrows<UnsupportedError>(
          () => (map as dynamic)['new'] = 'tamper',
        );
        return const Pass();
      },
    )
    ..add('security_resilience/class_5_payload_blind_confidentiality', (ctx) {
      final tree = RadixTree<String>()
        ..insert('superSecretToken', 'secretValue');

      try {
        final _ = tree['absentSecretToken'];
        _fail('Expected RadixKeyNotFoundException');
      } on RadixKeyNotFoundException catch (e) {
        expect(e.errorCode).toEqual(RadixTreeErrorCode.keyNotFound);
        expect(e.errorId).toEqual('key-not-found');
        expect(e.message).toEqual('Radix tree key not found.');
        expect(e.toString()).toContain('Radix tree key not found.');
        expect(e.toString().contains('absentSecretToken')).toBeFalsy();
      }

      try {
        tree.search('secret\ud800key');
        _fail('Expected InvalidRadixKeyException');
      } on InvalidRadixKeyException catch (e) {
        expect(e.errorCode).toEqual(RadixTreeErrorCode.invalidKey);
        expect(e.errorId).toEqual('invalid-key');
        expect(
          e.message,
        ).toEqual('Radix tree key contains an invalid Unicode scalar.');
        expect(e.toString().contains('secret')).toBeFalsy();
      }

      final treeStr = tree.toString();
      expect(
        treeStr,
      ).toEqual('RadixTree(count: 1, nodeCount: 2, edgeCount: 1)');
      expect(treeStr.contains('superSecretToken')).toBeFalsy();
      expect(treeStr.contains('secretValue')).toBeFalsy();

      const entry = RadixEntry('confidentialPassword', 'superSecret');
      expect(entry.toString()).toEqual('RadixEntry(<redacted>, <redacted>)');
      expect(entry.toString().contains('confidentialPassword')).toBeFalsy();
      expect(entry.toString().contains('superSecret')).toBeFalsy();
      return const Pass();
    })
    ..add('core/supports_empty_string_root_key', (ctx) {
      final tree = RadixTree<int>();
      expect(tree.insert('', 100)).toBeTruthy();
      expect(tree.count).toEqual(1);
      expect(tree.size).toEqual(1);
      expect(tree.search('')).toEqual(100);
      expect(tree.get('')).toEqual(100);
      expect(tree.containsKey('')).toBeTruthy();
      expect(tree['']).toEqual(100);
      expect(tree.isValid()).toBeTruthy();

      expect(tree.insert('', 200)).toBeFalsy();
      expect(tree.count).toEqual(1);
      expect(tree['']).toEqual(200);

      expect(tree.startsWith('')).toBeTruthy();
      final words = tree.wordsWithPrefix('');
      expect(words.length).toEqual(1);
      expect(words.first == const RadixEntry('', 200)).toBeTruthy();

      final lpm = tree.longestPrefixMatch('anything');
      expect(lpm).not.toBeNull();
      expect(lpm!.key).toEqual('');
      expect(lpm.value).toEqual(200);
      expect(tree.longestPrefixOf('anything')).toEqual('');

      expect(tree.delete('')).toBeTruthy();
      expect(tree.isEmpty).toBeTruthy();
      expect(tree.delete('')).toBeFalsy();
      return const Pass();
    })
    ..add('core/handles_all_4_dt14_insertion_cases_and_exact_updates', (ctx) {
      final tree = RadixTree<String>();

      expect(tree.insert('apple', 'fruit')).toBeTruthy();
      expect(tree.insert('banana', 'fruit')).toBeTruthy();
      expect(tree.count).toEqual(2);
      expect(tree.isValid()).toBeTruthy();

      expect(tree.insert('applesauce', 'food')).toBeTruthy();
      expect(tree.count).toEqual(3);
      expect(tree.search('applesauce')).toEqual('food');
      expect(tree.isValid()).toBeTruthy();

      expect(tree.insert('ban', 'action')).toBeTruthy();
      expect(tree.count).toEqual(4);
      expect(tree.search('ban')).toEqual('action');
      expect(tree.search('banana')).toEqual('fruit');
      expect(tree.isValid()).toBeTruthy();

      expect(tree.insert('bandana', 'cloth')).toBeTruthy();
      expect(tree.count).toEqual(5);
      expect(tree.search('bandana')).toEqual('cloth');
      expect(tree.search('banana')).toEqual('fruit');
      expect(tree.search('ban')).toEqual('action');
      expect(tree.isValid()).toBeTruthy();

      expect(tree.insert('apple', 'green_fruit')).toBeFalsy();
      expect(tree.count).toEqual(5);
      expect(tree.search('apple')).toEqual('green_fruit');
      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('core/constructors_fromEntries_and_fromMap', (ctx) {
      final entries = [const RadixEntry('k1', 1), const RadixEntry('k2', 2)];
      final tree1 = RadixTree.fromEntries(entries);
      expect(tree1.count).toEqual(2);
      expect(tree1['k1']).toEqual(1);
      expect(tree1['k2']).toEqual(2);

      final map = {'a': 10, 'b': 20, 'c': 30};
      final tree2 = RadixTree.fromMap(map);
      expect(tree2.count).toEqual(3);
      expect(tree2.toMap()).toEqual(map);
      return const Pass();
    })
    ..add('core/longestPrefixMatch_and_longestPrefixOf_ip_routing', (ctx) {
      final routingTable = RadixTree<String>()
        ..insert('10', 'net-10')
        ..insert('10.0', 'net-10.0')
        ..insert('10.0.0', 'net-10.0.0');

      expect(routingTable.longestPrefixOf('10.0.0.1')).toEqual('10.0.0');
      expect(
        routingTable.longestPrefixMatch('10.0.0.1')?.value,
      ).toEqual('net-10.0.0');

      expect(routingTable.longestPrefixOf('10.0.1.1')).toEqual('10.0');
      expect(routingTable.longestPrefixOf('10.1.1.1')).toEqual('10');
      expect(routingTable.longestPrefixOf('192.168.1.1')).toBeNull();
      expect(routingTable.longestPrefixMatch('192.168.1.1')).toBeNull();
      return const Pass();
    })
    ..add('core/startsWith_and_prefix_queries', (ctx) {
      final tree = RadixTree<int>()
        ..insert('cat', 1)
        ..insert('caterpillar', 2)
        ..insert('catastrophe', 3)
        ..insert('dog', 4);

      expect(tree.isNotEmpty).toBeTruthy();
      expect(tree.startsWith('cat')).toBeTruthy();
      expect(tree.startsWith('cater')).toBeTruthy();
      expect(tree.startsWith('catastrophic')).toBeFalsy();
      expect(tree.startsWith('cow')).toBeFalsy();
      expect(tree.startsWith('zebra')).toBeFalsy();

      expect(tree.wordsWithPrefix('catb').isEmpty).toBeTruthy();
      expect(tree.wordsWithPrefix('cat').length).toEqual(3);

      expect(
        tree.keysWithPrefix('cat'),
      ).toEqual(['cat', 'catastrophe', 'caterpillar']);
      expect(tree.keysWithPrefix('dog')).toEqual(['dog']);
      expect(tree.keysWithPrefix('missing').isEmpty).toBeTruthy();
      expect(tree.wordsWithPrefix('missing').isEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('core/delete_missing_key_or_non_matching_prefix_is_no_op', (ctx) {
      final tree = RadixTree<int>()
        ..insert('apple', 1)
        ..insert('application', 2);

      expect(tree.delete('app')).toBeFalsy();
      expect(tree.delete('apples')).toBeFalsy();
      expect(tree.delete('banana')).toBeFalsy();
      expect(tree.count).toEqual(2);
      return const Pass();
    })
    ..add('core/radix_entry_accessors_equality_and_hashCode', (ctx) {
      const e1 = RadixEntry('foo', 42);
      const e2 = RadixEntry('foo', 42);
      const e3 = RadixEntry('foo', 99);
      const e4 = RadixEntry('bar', 42);

      expect(e1.$1).toEqual('foo');
      expect(e1.$2).toEqual(42);
      expect(e1.key).toEqual('foo');
      expect(e1.value).toEqual(42);
      expect(e1 == e2).toBeTruthy();
      expect(e1.hashCode).toEqual(e2.hashCode);
      expect(e1 == e3).toBeFalsy();
      expect(e1 == e4).toBeFalsy();
      return const Pass();
    })
    ..add('core/operator_index_assign_updates_and_inserts', (ctx) {
      final tree = RadixTree<int>();
      tree['alpha'] = 1;
      expect(tree['alpha']).toEqual(1);
      tree['alpha'] = 2;
      expect(tree['alpha']).toEqual(2);
      expect(tree.count).toEqual(1);
      return const Pass();
    })
    ..add('property/200_operations_differential_vs_splay_tree_map', (ctx) {
      final tree = RadixTree<int>();
      final oracle = SplayTreeMap<String, int>();
      final rng = math.Random(42);

      final sampleWords = [
        '',
        'a',
        'aa',
        'ab',
        'abc',
        'abcd',
        'abce',
        'abd',
        'b',
        'ba',
        'banana',
        'bandana',
        'cat',
        'cater',
        'caterpillar',
        'dog',
        'dorm',
        '😀',
        '😁',
        '😀😁',
        'é',
        'e\u0301',
      ];

      for (var op = 0; op < 200; op++) {
        final action = rng.nextInt(6);
        final key = sampleWords[rng.nextInt(sampleWords.length)];

        switch (action) {
          case 0:
          case 1:
            final value = rng.nextInt(1000);
            final treeNew = tree.insert(key, value);
            final oracleNew = !oracle.containsKey(key);
            oracle[key] = value;
            expect(treeNew).toEqual(oracleNew);
            expect(tree.count).toEqual(oracle.length);
            expect(tree.isValid()).toBeTruthy();
            break;

          case 2:
            final treeDeleted = tree.delete(key);
            final oracleDeleted = oracle.remove(key) != null;
            expect(treeDeleted).toEqual(oracleDeleted);
            expect(tree.count).toEqual(oracle.length);
            expect(tree.isValid()).toBeTruthy();
            break;

          case 3:
            final treeVal = tree.search(key);
            final oracleVal = oracle[key];
            expect(treeVal).toEqual(oracleVal);
            expect(tree.containsKey(key)).toEqual(oracle.containsKey(key));
            break;

          case 4:
            expect(tree.keys).toEqual(oracle.keys.toList());
            expect(tree.toMap()).toEqual(oracle);
            break;

          case 5:
            final runes = key.runes.toList();
            final prefix = runes.isEmpty
                ? ''
                : String.fromCharCodes(
                    runes.take(rng.nextInt(runes.length + 1)),
                  );
            final expectedKeys =
                oracle.keys.where((k) => k.startsWith(prefix)).toList();
            expect(tree.keysWithPrefix(prefix)).toEqual(expectedKeys);
            expect(tree.startsWith(prefix)).toEqual(expectedKeys.isNotEmpty);
            break;
        }
      }

      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('fuzz/10000_random_mutations_preserve_invariants', (ctx) {
      final tree = RadixTree<int>();
      final oracle = <String, int>{};
      final rng = math.Random(1337);

      final alphabet = ['a', 'b', 'c', 'd', 'e', '😀', '😁', 'e\u0301'];

      String randomKey() {
        if (rng.nextInt(20) == 0) return '';
        final len = rng.nextInt(6) + 1;
        final buffer = StringBuffer();
        for (var i = 0; i < len; i++) {
          buffer.write(alphabet[rng.nextInt(alphabet.length)]);
        }
        return buffer.toString();
      }

      for (var iter = 0; iter < 10000; iter++) {
        final key = randomKey();
        if (rng.nextBool()) {
          final val = rng.nextInt(500);
          tree.insert(key, val);
          oracle[key] = val;
        } else {
          tree.delete(key);
          oracle.remove(key);
        }

        if (iter % 1000 == 0) {
          expect(tree.count).toEqual(oracle.length);
          expect(tree.isValid()).toBeTruthy();
        }
      }

      expect(tree.count).toEqual(oracle.length);
      expect(tree.isValid()).toBeTruthy();

      for (final MapEntry(:key, :value) in oracle.entries) {
        expect(tree.search(key)).toEqual(value);
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
