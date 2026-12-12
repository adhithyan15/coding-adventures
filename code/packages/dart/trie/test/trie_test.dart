import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_trie/trie.dart';

E _expectThrows<E extends Object>(void Function() body) {
  try {
    body();
  } on E catch (err) {
    return err;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('construction/starts-empty-with-valid-root', (_) {
      final trie = Trie<String>();

      expect(trie.count).toBe(0);
      expect(trie.isEmpty).toBeTruthy();
      expect(trie.search('anything')).toBeNull();
      expect(trie.containsKey('anything')).toBeFalsy();
      expect(trie.startsWith('')).toBeFalsy();
      expect(trie.allWords()).toHaveLength(0);
      expect(trie.keys).toHaveLength(0);
      expect(trie.entries).toHaveLength(0);
      expect(trie.isValid()).toBeTruthy();
      expect(trie.toString()).toBe('Trie(size: 0)');
      return const Pass();
    })
    ..add('construction/distinguishes-exact-keys-from-paths', (_) {
      final trie = Trie<int>()..insert('hello', 7);

      expect(trie.search('hello')).toBe(7);
      expect(trie.containsKey('hello')).toBeTruthy();
      expect(trie.search('hell')).toBeNull();
      expect(trie.containsKey('hell')).toBeFalsy();
      expect(trie.search('hellos')).toBeNull();
      expect(trie.count).toBe(1);
      expect(trie.isEmpty).toBeFalsy();
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('construction/upserts-without-changing-count', (_) {
      final trie = Trie<String>()
        ..insert('app', 'first')
        ..insert('app', 'second');

      expect(trie.count).toBe(1);
      expect(trie.search('app')).toBe('second');
      expect(trie['app']).toBe('second');
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('construction/tracks-nullable-endpoint-values', (_) {
      final trie = Trie<String?>()..insert('nullable', null);

      expect(trie.search('nullable')).toBeNull();
      expect(trie.containsKey('nullable')).toBeTruthy();
      expect(trie['nullable']).toBeNull();
      expect(trie.count).toBe(1);

      trie.insert('nullable', 'now present');
      expect(trie.count).toBe(1);
      expect(trie.search('nullable')).toBe('now present');
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('construction/index-assignment-and-missing-lookup', (_) {
      final trie = Trie<int>();
      trie['answer'] = 42;
      const sensitiveMissingKey = 'customer-secret-token';

      expect(trie['answer']).toBe(42);
      final err = _expectThrows<StateError>(() => trie[sensitiveMissingKey]);
      expect(err.toString().contains(sensitiveMissingKey)).toBeFalsy();
      expect(trie.toString()).toBe('Trie(size: 1)');
      return const Pass();
    })
    ..add('construction/rejects-malformed-utf16-without-mutating', (_) {
      final trie = Trie<int>()..insert('safe', 1);
      final loneLeadSurrogate = String.fromCharCode(0xd800);
      final loneTrailSurrogate = String.fromCharCode(0xdc00);
      final trailingSurrogateAfterMiss = 'missing$loneLeadSurrogate';

      for (final invalid in [
        loneLeadSurrogate,
        loneTrailSurrogate,
        trailingSurrogateAfterMiss,
      ]) {
        _expectThrows<ArgumentError>(() => trie.insert(invalid, 2));
        _expectThrows<ArgumentError>(() => trie.search(invalid));
        _expectThrows<ArgumentError>(() => trie.containsKey(invalid));
        _expectThrows<ArgumentError>(() => trie[invalid]);
        _expectThrows<ArgumentError>(() => trie.delete(invalid));
        _expectThrows<ArgumentError>(() => trie.startsWith(invalid));
        _expectThrows<ArgumentError>(() => trie.wordsWithPrefix(invalid));
        _expectThrows<ArgumentError>(() => trie.longestPrefixMatch(invalid));
        expect(trie.count).toBe(1);
        expect(trie.search('safe')).toBe(1);
        expect(trie.isValid()).toBeTruthy();
      }
      return const Pass();
    })
    ..add('prefix/shares-prefixes-and-scalar-lexicographic-order', (_) {
      final trie = Trie<int>()
        ..insert('apply', 4)
        ..insert('apt', 5)
        ..insert('apple', 2)
        ..insert('app', 1)
        ..insert('application', 3)
        ..insert('banana', 6);

      expect(trie.startsWith('app')).toBeTruthy();
      expect(trie.startsWith('apz')).toBeFalsy();
      expect(trie.wordsWithPrefix('app')).toEqual(<TrieEntry<int>>[
        ('app', 1),
        ('apple', 2),
        ('application', 3),
        ('apply', 4),
      ]);
      expect(trie.allWords()).toEqual(<TrieEntry<int>>[
        ('app', 1),
        ('apple', 2),
        ('application', 3),
        ('apply', 4),
        ('apt', 5),
        ('banana', 6),
      ]);
      expect(trie.keys).toEqual([
        'app',
        'apple',
        'application',
        'apply',
        'apt',
        'banana',
      ]);
      expect(trie.entries).toEqual(trie.allWords());
      expect(trie.wordsWithPrefix('missing')).toHaveLength(0);
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('prefix/defines-empty-key-and-empty-prefix-behavior', (_) {
      final trie = Trie<String>()
        ..insert('branch', 'branch value')
        ..insert('', 'root value');

      expect(trie.containsKey('')).toBeTruthy();
      expect(trie.search('')).toBe('root value');
      expect(trie.startsWith('')).toBeTruthy();
      expect(trie.wordsWithPrefix('')).toEqual(<TrieEntry<String>>[
        ('', 'root value'),
        ('branch', 'branch value'),
      ]);
      expect(trie.count).toBe(2);
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('prefix/uses-unicode-scalars-without-normalization', (_) {
      final trie = Trie<String>()
        ..insert('\u{1F600}', 'emoji')
        ..insert('\u00E9', 'precomposed')
        ..insert('e\u0301', 'decomposed')
        ..insert('a', 'ascii');

      expect(trie.search('\u{1F600}')).toBe('emoji');
      expect(trie.search('\u00E9')).toBe('precomposed');
      expect(trie.search('e\u0301')).toBe('decomposed');
      expect(trie.keys).toEqual(['a', 'e\u0301', '\u00E9', '\u{1F600}']);
      expect(trie.count).toBe(4);
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('prefix/is-case-sensitive', (_) {
      final trie = Trie<bool>()..insert('Hello', true);

      expect(trie.containsKey('Hello')).toBeTruthy();
      expect(trie.containsKey('hello')).toBeFalsy();
      expect(trie.startsWith('H')).toBeTruthy();
      expect(trie.startsWith('h')).toBeFalsy();
      return const Pass();
    })
    ..add('longest_prefix/returns-deepest-stored-endpoint', (_) {
      final trie = Trie<int>()
        ..insert('a', 1)
        ..insert('ab', 2)
        ..insert('abc', 3)
        ..insert('abcd', 4)
        ..insert('xyz', 9);

      expect(trie.longestPrefixMatch('abcde') == ('abcd', 4)).toBeTruthy();
      expect(trie.longestPrefixMatch('abc') == ('abc', 3)).toBeTruthy();
      expect(trie.longestPrefixMatch('a') == ('a', 1)).toBeTruthy();
      expect(trie.longestPrefixMatch('no-match')).toBeNull();
      return const Pass();
    })
    ..add('longest_prefix/empty-key-as-longest-available-prefix', (_) {
      final trie = Trie<String>()
        ..insert('', 'fallback')
        ..insert('api', 'api route');

      expect(trie.longestPrefixMatch('unknown') == ('', 'fallback'))
          .toBeTruthy();
      expect(
        trie.longestPrefixMatch('api/v1') == ('api', 'api route'),
      ).toBeTruthy();
      expect(trie.longestPrefixMatch('') == ('', 'fallback')).toBeTruthy();
      return const Pass();
    })
    ..add('longest_prefix/does-not-materialize-after-missing-edge', (_) {
      final trie = Trie<int>()..insert('api', 1);
      final hugeMiss = 'z${List<String>.filled(1000000, 'x').join()}';

      expect(trie.longestPrefixMatch(hugeMiss)).toBeNull();
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('deletion/deletes-leaf-and-reports-missing-as-noop', (_) {
      final trie = Trie<int>()..insert('apple', 1);

      expect(trie.delete('apple')).toBeTruthy();
      expect(trie.delete('apple')).toBeFalsy();
      expect(trie.containsKey('apple')).toBeFalsy();
      expect(trie.startsWith('a')).toBeFalsy();
      expect(trie.count).toBe(0);
      expect(trie.isEmpty).toBeTruthy();
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('deletion/deletes-endpoint-preserving-descendants', (_) {
      final trie = Trie<int>()
        ..insert('app', 1)
        ..insert('apple', 2);

      expect(trie.delete('app')).toBeTruthy();
      expect(trie.search('app')).toBeNull();
      expect(trie.search('apple')).toBe(2);
      expect(trie.wordsWithPrefix('app')).toEqual(<TrieEntry<int>>[
        ('apple', 2),
      ]);
      expect(trie.count).toBe(1);
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('deletion/deletes-descendant-preserving-shared-endpoint', (_) {
      final trie = Trie<int>()
        ..insert('app', 1)
        ..insert('apple', 2)
        ..insert('apt', 3);

      expect(trie.delete('apple')).toBeTruthy();
      expect(trie.search('app')).toBe(1);
      expect(trie.search('apt')).toBe(3);
      expect(trie.startsWith('appl')).toBeFalsy();
      expect(trie.count).toBe(2);
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('deletion/deletes-empty-key-preserving-branches', (_) {
      final trie = Trie<String>()
        ..insert('', 'root')
        ..insert('child', 'value');

      expect(trie.delete('')).toBeTruthy();
      expect(trie.containsKey('')).toBeFalsy();
      expect(trie.search('child')).toBe('value');
      expect(trie.startsWith('')).toBeTruthy();
      expect(trie.count).toBe(1);
      expect(trie.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('deletion/returns-to-canonical-empty-root', (_) {
      final trie = Trie<int>();
      for (final key in ['a', 'ab', 'abc', 'b', 'ba']) {
        trie.insert(key, key.length);
      }
      for (final key in ['ab', 'a', 'ba', 'abc', 'b']) {
        expect(trie.delete(key)).toBeTruthy();
        expect(trie.isValid()).toBeTruthy();
      }

      expect(trie.count).toBe(0);
      expect(trie.allWords()).toHaveLength(0);
      expect(trie.startsWith('')).toBeFalsy();
      return const Pass();
    })
    ..add('stack_safety/long-keys-do-not-depend-on-host-stack', (_) {
      final repeatedA = List<String>.filled(50000, 'a').join();
      final longKey = '$repeatedA\u{1F600}';
      final trie = Trie<int>()..insert(longKey, 99);

      expect(trie.search(longKey)).toBe(99);
      expect(
        trie.startsWith(List<String>.filled(40000, 'a').join()),
      ).toBeTruthy();
      expect(
        trie.longestPrefixMatch('${longKey}suffix') == (longKey, 99),
      ).toBeTruthy();
      expect(trie.allWords()).toEqual(<TrieEntry<int>>[(longKey, 99)]);
      expect(trie.isValid()).toBeTruthy();
      expect(trie.delete(longKey)).toBeTruthy();
      expect(trie.isValid()).toBeTruthy();
      expect(trie.isEmpty).toBeTruthy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
