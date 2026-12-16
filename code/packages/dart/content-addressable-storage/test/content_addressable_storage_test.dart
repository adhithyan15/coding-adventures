/// Core CAS02 tests: identifiers, digests, algorithms, and the facade.
///
/// Every branch is covered by construction: each validation accepts and
/// rejects, each facade path succeeds and fails typed, and equality walks
/// every arc. The 4-byte FNV-1a test hash keeps vectors tiny; production
/// callers inject real hashes (e.g. the repo's Dart sha256 lane).
library;

import 'dart:typed_data';

import 'package:test/test.dart';

import 'package:coding_adventures_content_addressable_storage/content_addressable_storage.dart';

Uint8List _fnv32(Uint8List data) {
  var h = 0x811c9dc5;
  for (final b in data) {
    h ^= b;
    h = (h * 0x01000193) & 0xFFFFFFFF;
  }
  return Uint8List.fromList(
      [(h >> 24) & 0xFF, (h >> 16) & 0xFF, (h >> 8) & 0xFF, h & 0xFF]);
}

HashAlgorithm _test32() =>
    HashAlgorithm(name: 'test32', digestSize: 4, hashBytes: _fnv32);

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

/// A backend that fails every call with [error].
class _ThrowingBackend implements ObjectBackend {
  _ThrowingBackend(this.error);

  final Object error;

  @override
  Uint8List? read(Digest address) => throw error;

  @override
  Uint8List putIfAbsent(Digest address, Uint8List data) => throw error;
}

/// A backend that always returns [bytes], honestly or not.
class _FixedBackend implements ObjectBackend {
  _FixedBackend(this.bytes);

  final Uint8List bytes;

  @override
  Uint8List? read(Digest address) => bytes;

  @override
  Uint8List putIfAbsent(Digest address, Uint8List data) => bytes;
}

void main() {
  group('Digest', () {
    test('constructs, spells hex, and reports length', () {
      final d = Digest('sha256', _bytes([0, 171, 255, 16]));
      expect(d.algorithm, equals('sha256'));
      expect(d.hex, equals('00abff10'));
      expect(d.length, equals(4));
    });

    test('copies bytes on the way in and out', () {
      final input = _bytes([1, 2, 3, 4]);
      final d = Digest('a1', input);
      input[0] = 9;
      expect(d.hex, equals('01020304'));
      d.value[1] = 9;
      expect(d.hex, equals('01020304'));
    });

    test('rejects bad algorithm identifiers', () {
      for (final bad in ['', 'SHA256', 'a/b', 'a b', 'a' * 33, '9abc']) {
        expect(() => Digest(bad, _bytes([0])), throwsA(isA<InvalidDigest>()),
            reason: bad);
      }
      expect(Digest('a', _bytes([0])).algorithm, equals('a'));
      expect(Digest('z-9_0', _bytes([0])).algorithm, equals('z-9_0'));
    });

    test('rejects bad value lengths', () {
      expect(() => Digest('a', _bytes([])), throwsA(isA<InvalidDigest>()));
      expect(() => Digest('a', Uint8List(65)), throwsA(isA<InvalidDigest>()));
      expect(Digest('a', Uint8List(64)).length, equals(64));
    });

    test('fromHex round-trips and rejects sloppy encodings', () {
      final d = Digest.fromHex('x', '00abff10');
      expect(d.hex, equals('00abff10'));
      for (final bad in [
        '',
        '0',
        '00A',
        '00ABFF10',
        'zz',
        '00abff1',
        '0' * 130
      ]) {
        expect(() => Digest.fromHex('x', bad), throwsA(isA<InvalidDigest>()),
            reason: bad);
      }
    });

    test('equality walks every arc', () {
      final d = Digest('a', _bytes([1, 2]));
      expect(d == d, isTrue);
      expect(Digest('a', _bytes([1, 2])), equals(d));
      expect(d.hashCode, equals(Digest('a', _bytes([1, 2])).hashCode));
      expect(Digest('b', _bytes([1, 2])) == d, isFalse);
      expect(Digest('a', _bytes([1, 3])) == d, isFalse);
      expect(Digest('a', _bytes([1, 2, 3])) == d, isFalse);
      expect(d == 'a', isFalse);
    });
  });

  group('HashAlgorithm', () {
    test('rejects bad descriptions', () {
      expect(() => HashAlgorithm(name: 'X', digestSize: 4, hashBytes: _fnv32),
          throwsA(isA<InvalidDigest>()));
      expect(() => HashAlgorithm(name: 'ok', digestSize: 0, hashBytes: _fnv32),
          throwsA(isA<InvalidDigest>()));
      expect(() => HashAlgorithm(name: 'ok', digestSize: 65, hashBytes: _fnv32),
          throwsA(isA<InvalidDigest>()));
    });

    test('digest validates provider output', () {
      final algo = _test32();
      expect(algo.digest(_bytes([104, 105])).hex.length, equals(8));
      final throwing = HashAlgorithm(
          name: 'boom', digestSize: 4, hashBytes: (_) => throw StateError('x'));
      expect(() => throwing.digest(_bytes([0])), throwsA(isA<InvalidDigest>()));
      final short = HashAlgorithm(
          name: 'short', digestSize: 4, hashBytes: (_) => _bytes([1]));
      expect(() => short.digest(_bytes([0])), throwsA(isA<InvalidDigest>()));
    });

    test('validate accepts matches and rejects mismatches', () {
      final algo = _test32();
      final good = algo.digest(_bytes([7]));
      algo.validate(good);
      final other = HashAlgorithm(name: 'o', digestSize: 4, hashBytes: _fnv32)
          .digest(_bytes([7]));
      expect(() => algo.validate(other), throwsA(isA<InvalidDigest>()));
      final wide = HashAlgorithm(
          name: 'test32',
          digestSize: 5,
          hashBytes: (d) {
            final out = _fnv32(d);
            return Uint8List.fromList([...out, 0]);
          }).digest(_bytes([7]));
      expect(() => algo.validate(wide), throwsA(isA<InvalidDigest>()));
    });
  });

  group('VerifiedCAS', () {
    VerifiedCAS cas(ObjectBackend backend) => VerifiedCAS(backend, _test32());

    test('put and get round-trip with identical addresses', () {
      final memory = MemoryBackend();
      final address = cas(memory).put(_bytes([1, 2, 3]));
      expect(address, equals(_test32().digest(_bytes([1, 2, 3]))));
      expect(cas(memory).get(address), equals([1, 2, 3]));
      expect(cas(memory).put(_bytes([1, 2, 3])), equals(address));
    });

    test('missing reads become MissingObject with the address', () {
      final address = _test32().digest(_bytes([9]));
      try {
        cas(MemoryBackend()).get(address);
        fail('must throw');
      } on MissingObject catch (error) {
        expect(error.address, equals(address));
      }
    });

    test('colliding provider turns the second put corrupt', () {
      final constant = HashAlgorithm(
          name: 'const', digestSize: 2, hashBytes: (_) => _bytes([0, 0]));
      final c = VerifiedCAS(MemoryBackend(), constant);
      c.put(_bytes([1]));
      expect(() => c.put(_bytes([2])), throwsA(isA<CorruptObject>()));
    });

    test('wrong stored bytes are corrupt, never returned', () {
      final address = _test32().digest(_bytes([1]));
      expect(() => cas(_FixedBackend(_bytes([2, 2, 2, 2]))).get(address),
          throwsA(isA<CorruptObject>()));
    });

    test('typed backend failures pass through, others wrap', () {
      final address = _test32().digest(_bytes([1]));
      final typed = BackendError('down');
      expect(() => cas(_ThrowingBackend(typed)).get(address),
          throwsA(same(typed)));
      try {
        cas(_ThrowingBackend(StateError('disk gone'))).get(address);
        fail('must throw');
      } on BackendError catch (error) {
        expect(error.cause, isA<StateError>());
      }
      expect(() => cas(_ThrowingBackend(typed)).put(_bytes([1])),
          throwsA(same(typed)));
    });

    test('wrong-algorithm get fails before backend access', () {
      var touched = false;
      final probe = _ProbeBackend(() => touched = true);
      final foreign =
          HashAlgorithm(name: 'nope', digestSize: 4, hashBytes: _fnv32)
              .digest(_bytes([1]));
      expect(() => cas(probe).get(foreign), throwsA(isA<InvalidDigest>()));
      expect(touched, isFalse);
    });

    test('error vocabulary renders and put wraps provider failures', () {
      final tooLarge = ObjectTooLarge(9, 4);
      expect(tooLarge.size, equals(9));
      expect(tooLarge.limit, equals(4));
      expect(tooLarge.toString(), contains('ObjectTooLarge'));
      try {
        VerifiedCAS(_ThrowingBackend(StateError('disk gone')), _test32())
            .put(_bytes([1]));
        fail('must throw');
      } on BackendError catch (error) {
        expect(error.cause, isA<StateError>());
        expect(error.toString(), contains('BackendError'));
      }
    });
  });
}

/// Records whether the facade reached it.
class _ProbeBackend implements ObjectBackend {
  _ProbeBackend(this.onAccess);

  final void Function() onAccess;

  @override
  Uint8List? read(Digest address) {
    onAccess();
    return null;
  }

  @override
  Uint8List putIfAbsent(Digest address, Uint8List data) {
    onAccess();
    return data;
  }
}
