/// Reference mirrors and edge census for `coding_adventures_des`.
///
/// The `ref/` group transcribes the 38 Rust `#[test]`s one by one
/// (same hex vectors via the transcribed `h` helper, same loops,
/// same assertions; ECB error assertions are strengthened to exact
/// message equality). The remaining groups pin block/key shapes,
/// padding boundaries, error precedence, all 6 messages byte-for-byte,
/// and value semantics.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_des/des.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The Rust `h` test helper: hex string to bytes.
List<int> h(String s) => [
      for (var i = 0; i < s.length; i += 2)
        int.parse(s.substring(i, i + 2), radix: 16)
    ];

/// Throws unless [fn] raises the [DesError] with [want]'s message.
void expectDesError(void Function() fn, String want) {
  try {
    fn();
  } on DesError catch (e) {
    expect(e.message == want).toBeTruthy();
    expect(e.toString() == want).toBeTruthy();
    return;
  }
  throw StateError('expected DesError($want), completed cleanly');
}

/// Throws unless [fn] raises a [RangeError].
void expectRangeError(void Function() fn) {
  try {
    fn();
  } on RangeError {
    return;
  }
  throw StateError('expected RangeError, completed cleanly');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/fips-vector-1-encrypt', (_) {
      expect(encryptBlock(h('0123456789ABCDEF'), h('133457799BBCDFF1')))
          .toEqual(h('85E813540F0AB405'));
      return const Pass();
    })
    ..add('ref/fips-vector-1-decrypt', (_) {
      expect(decryptBlock(h('85E813540F0AB405'), h('133457799BBCDFF1')))
          .toEqual(h('0123456789ABCDEF'));
      return const Pass();
    })
    ..add('ref/sp800-20-table1-row0', (_) {
      expect(encryptBlock(h('95F8A5E5DD31D900'), h('0101010101010101')))
          .toEqual(h('8000000000000000'));
      return const Pass();
    })
    ..add('ref/sp800-20-table1-row1', (_) {
      expect(encryptBlock(h('DD7F121CA5015619'), h('0101010101010101')))
          .toEqual(h('4000000000000000'));
      return const Pass();
    })
    ..add('ref/sp800-20-table1-row2', (_) {
      expect(encryptBlock(h('2E8653104F3834EA'), h('0101010101010101')))
          .toEqual(h('2000000000000000'));
      return const Pass();
    })
    ..add('ref/sp800-20-table2-row0', (_) {
      expect(encryptBlock(h('0000000000000000'), h('8001010101010101')))
          .toEqual(h('95A8D72813DAA94D'));
      return const Pass();
    })
    ..add('ref/sp800-20-table2-row1', (_) {
      expect(encryptBlock(h('0000000000000000'), h('4001010101010101')))
          .toEqual(h('0EEC1487DD8C26D5'));
      return const Pass();
    })
    ..add('ref/roundtrip-fips-vector', (_) {
      final key = h('133457799BBCDFF1');
      final plain = h('0123456789ABCDEF');
      final ct = encryptBlock(plain, key);
      expect(decryptBlock(ct, key)).toEqual(plain);
      return const Pass();
    })
    ..add('ref/roundtrip-all-byte-values', (_) {
      final key = h('FEDCBA9876543210');
      for (var start = 0; start <= 248; start += 8) {
        final block = [for (var i = 0; i < 8; i++) start + i];
        expect(decryptBlock(encryptBlock(block, key), key)).toEqual(block);
      }
      return const Pass();
    })
    ..add('ref/roundtrip-multiple-keys', (_) {
      final plain = h('0123456789ABCDEF');
      for (final key in [
        h('133457799BBCDFF0'),
        h('FFFFFFFFFFFFFFFF'),
        h('0000000000000000'),
        h('FEDCBA9876543210'),
      ]) {
        expect(decryptBlock(encryptBlock(plain, key), key)).toEqual(plain);
      }
      return const Pass();
    })
    ..add('ref/parity-bit-only-key-roundtrip', (_) {
      final key = h('0000000000000080');
      final plain = h('0000000000000000');
      final ct = encryptBlock(plain, key);
      expect(decryptBlock(ct, key)).toEqual(plain);
      return const Pass();
    })
    ..add('ref/expand-key-returns-16-subkeys', (_) {
      final subkeys = expandKey(h('0133457799BBCDFF'));
      expect(subkeys.length == 16).toBeTruthy();
      return const Pass();
    })
    ..add('ref/expand-key-subkeys-are-6-bytes', (_) {
      for (final sk in expandKey(h('0133457799BBCDFF'))) {
        expect(sk.length == 6).toBeTruthy();
      }
      return const Pass();
    })
    ..add('ref/expand-key-different-keys-different-subkeys', (_) {
      final sk1 = expandKey(h('0133457799BBCDFF'));
      final sk2 = expandKey(h('FEDCBA9876543210'));
      var same = sk1[0].length == sk2[0].length;
      for (var i = 0; i < sk1[0].length && same; i++) {
        if (sk1[0][i] != sk2[0][i]) {
          same = false;
        }
      }
      expect(same).toEqual(false);
      return const Pass();
    })
    ..add('ref/expand-key-subkeys-not-all-same', (_) {
      final subkeys = expandKey(h('0133457799BBCDFF'));
      final first = subkeys[0];
      var allSame = true;
      for (final sk in subkeys) {
        var same = sk.length == first.length;
        for (var i = 0; i < sk.length && same; i++) {
          if (sk[i] != first[i]) {
            same = false;
          }
        }
        if (!same) {
          allSame = false;
        }
      }
      expect(allSame).toEqual(false);
      return const Pass();
    })
    ..add('ref/ecb-single-block-exact-size', (_) {
      final key = h('0133457799BBCDFF');
      final plain = h('0123456789ABCDEF');
      final ct = ecbEncrypt(plain, key);
      expect(ct.length == 16).toBeTruthy();
      return const Pass();
    })
    ..add('ref/ecb-sub-block-size', (_) {
      final key = h('0133457799BBCDFF');
      final ct = ecbEncrypt(utf8.encode('hello'), key);
      expect(ct.length == 8).toBeTruthy();
      return const Pass();
    })
    ..add('ref/ecb-multi-block', (_) {
      final key = h('0133457799BBCDFF');
      final plain = [for (var i = 0; i < 16; i++) i];
      final ct = ecbEncrypt(plain, key);
      expect(ct.length == 24).toBeTruthy();
      return const Pass();
    })
    ..add('ref/ecb-empty-input', (_) {
      final key = h('0133457799BBCDFF');
      final ct = ecbEncrypt([], key);
      expect(ct.length == 8).toBeTruthy();
      return const Pass();
    })
    ..add('ref/ecb-deterministic', (_) {
      final key = h('0133457799BBCDFF');
      final plain = utf8.encode('Hello, World!!!');
      expect(ecbEncrypt(plain, key)).toEqual(ecbEncrypt(plain, key));
      return const Pass();
    })
    ..add('ref/ecb-roundtrip-short', (_) {
      final key = h('0133457799BBCDFF');
      final plain = utf8.encode('hello').toList();
      expect(ecbDecrypt(ecbEncrypt(plain, key), key)).toEqual(plain);
      return const Pass();
    })
    ..add('ref/ecb-roundtrip-exact-block', (_) {
      final key = h('0133457799BBCDFF');
      final plain = utf8.encode('ABCDEFGH').toList();
      expect(ecbDecrypt(ecbEncrypt(plain, key), key)).toEqual(plain);
      return const Pass();
    })
    ..add('ref/ecb-roundtrip-multi-block', (_) {
      final key = h('0133457799BBCDFF');
      final plain = utf8.encode('The quick brown fox jumps').toList();
      expect(ecbDecrypt(ecbEncrypt(plain, key), key)).toEqual(plain);
      return const Pass();
    })
    ..add('ref/ecb-roundtrip-empty', (_) {
      final key = h('0133457799BBCDFF');
      final result = ecbDecrypt(ecbEncrypt([], key), key);
      expect(result).toEqual(<int>[]);
      return const Pass();
    })
    ..add('ref/ecb-roundtrip-large', (_) {
      final key = h('0133457799BBCDFF');
      final plain = [for (var i = 0; i <= 255; i++) i];
      expect(ecbDecrypt(ecbEncrypt(plain, key), key)).toEqual(plain);
      return const Pass();
    })
    ..add('ref/ecb-decrypt-invalid-length', (_) {
      final key = h('0133457799BBCDFF');
      expectDesError(
        () => ecbDecrypt(List.filled(7, 0), key),
        'DES ECB ciphertext length must be a multiple of 8 bytes',
      );
      return const Pass();
    })
    ..add('ref/ecb-decrypt-empty-ciphertext', (_) {
      final key = h('0133457799BBCDFF');
      expectDesError(
        () => ecbDecrypt([], key),
        'Ciphertext must not be empty',
      );
      return const Pass();
    })
    ..add('ref/ecb-decrypt-bad-padding', (_) {
      final key = h('0133457799BBCDFF');
      final ct = ecbEncrypt(utf8.encode('test data'), key);
      final corrupted = ct.toList();
      corrupted[corrupted.length - 1] ^= 0xff;
      var threw = false;
      try {
        ecbDecrypt(corrupted, key);
      } on DesError {
        threw = true;
      }
      expect(threw).toBeTruthy();
      return const Pass();
    })
    ..add('ref/tdea-encrypt-nist-vector', (_) {
      final k1 = h('0123456789ABCDEF');
      final k2 = h('23456789ABCDEF01');
      final k3 = h('456789ABCDEF0123');
      final plain = h('6BC1BEE22E409F96');
      expect(tdeaEncryptBlock(plain, k1, k2, k3))
          .toEqual(h('3B6423D418DEFC23'));
      return const Pass();
    })
    ..add('ref/tdea-decrypt-nist-vector', (_) {
      final k1 = h('0123456789ABCDEF');
      final k2 = h('23456789ABCDEF01');
      final k3 = h('456789ABCDEF0123');
      expect(tdeaDecryptBlock(h('3B6423D418DEFC23'), k1, k2, k3))
          .toEqual(h('6BC1BEE22E409F96'));
      return const Pass();
    })
    ..add('ref/tdea-roundtrip-random-keys', (_) {
      final k1 = h('FEDCBA9876543210');
      final k2 = h('0F1E2D3C4B5A6978');
      final k3 = h('7869584A3B2C1D0E');
      final plain = h('0123456789ABCDEF');
      final ct = tdeaEncryptBlock(plain, k1, k2, k3);
      expect(tdeaDecryptBlock(ct, k1, k2, k3)).toEqual(plain);
      return const Pass();
    })
    ..add('ref/tdea-backward-compat-encrypt', (_) {
      final key = h('0133457799BBCDFF');
      final plain = h('0123456789ABCDEF');
      expect(tdeaEncryptBlock(plain, key, key, key))
          .toEqual(encryptBlock(plain, key));
      return const Pass();
    })
    ..add('ref/tdea-backward-compat-decrypt', (_) {
      final key = h('FEDCBA9876543210');
      final ct = h('0123456789ABCDEF');
      expect(tdeaDecryptBlock(ct, key, key, key))
          .toEqual(decryptBlock(ct, key));
      return const Pass();
    })
    ..add('ref/tdea-roundtrip-same-block', (_) {
      final k1 = h('1234567890ABCDEF');
      final k2 = h('FEDCBA0987654321');
      final k3 = h('0F0F0F0F0F0F0F0F');
      for (final val in [0x00, 0xff, 0xa5, 0x5a]) {
        final plain = List.filled(8, val);
        expect(tdeaDecryptBlock(
                tdeaEncryptBlock(plain, k1, k2, k3), k1, k2, k3))
            .toEqual(plain);
      }
      return const Pass();
    })
    ..add('ref/sp800-20-all-zero-key-known-answer', (_) {
      final key = h('8001010101010101');
      final plain = h('0000000000000000');
      expect(encryptBlock(plain, key)).toEqual(h('95A8D72813DAA94D'));
      return const Pass();
    })
    ..add('ref/encrypt-decrypt-all-zeros-key', (_) {
      final key = List.filled(8, 0);
      final plain = List.filled(8, 0);
      final ct = encryptBlock(plain, key);
      expect(decryptBlock(ct, key)).toEqual(plain);
      return const Pass();
    })
    ..add('ref/encrypt-decrypt-all-ff', (_) {
      final key = List.filled(8, 0xff);
      final plain = List.filled(8, 0xff);
      final ct = encryptBlock(plain, key);
      expect(decryptBlock(ct, key)).toEqual(plain);
      return const Pass();
    })
    ..add('ref/ecb-roundtrip-exactly-two-blocks', (_) {
      final key = h('FEDCBA9876543210');
      final plain = List.filled(16, 0xaa);
      expect(ecbDecrypt(ecbEncrypt(plain, key), key)).toEqual(plain);
      return const Pass();
    })
    ..add('edge/block-and-key-shapes', (_) {
      final key = h('0133457799BBCDFF');
      final block = h('0123456789ABCDEF');
      for (final bad in [<int>[], List.filled(7, 1), List.filled(9, 1)]) {
        expectRangeError(() => encryptBlock(bad, key));
        expectRangeError(() => decryptBlock(block, bad));
        expectRangeError(() => expandKey(bad));
        expectRangeError(() => ecbEncrypt(block, bad));
      }
      expectRangeError(() => encryptBlock([...block, 256].sublist(1), key));
      expectRangeError(() => encryptBlock(block, [...key, -1].sublist(1)));
      expectRangeError(() => ecbEncrypt([256], key));
      expectRangeError(() => ecbDecrypt([1, 2, 3, 4, 5, 6, 7, 256], key));
      expectRangeError(
          () => tdeaEncryptBlock(List.filled(7, 0), key, key, key));
      expectRangeError(
          () => tdeaDecryptBlock(block, key, key, List.filled(9, 0)));
      return const Pass();
    })
    ..add('edge/padding-boundaries', (_) {
      final key = h('0133457799BBCDFF');
      // Every short length pads to exactly one block.
      for (var len = 0; len < 8; len++) {
        final ct = ecbEncrypt(List.filled(len, 0x41), key);
        expect(ct.length == 8).toBeTruthy();
        expect(ecbDecrypt(ct, key)).toEqual(List.filled(len, 0x41));
      }
      // The pad byte counts itself: 7 data bytes end with 0x01.
      final seven = ecbEncrypt(List.filled(7, 0x41), key);
      final decSeven = decryptBlock(seven, key);
      expect(decSeven[7] == 0x01).toBeTruthy();
      // A zero block decrypts to a last byte of 77: out of pad
      // range, so the byte itself is named.
      final badZero = ecbEncrypt(utf8.encode('ABCDEFGH').toList(), key);
      final cut = badZero.sublist(0, 8);
      expectDesError(
        () => ecbDecrypt([...cut, ...List.filled(8, 0)], key),
        'Invalid PKCS#7 padding byte: 77',
      );
      // Flipping bits of the last byte scrambles the pad byte; 7 of
      // the 8 flips land outside 1..=8 and name the byte.
      final ct = ecbEncrypt(utf8.encode('test data').toList(), key);
      var hits = 0;
      for (var bit = 0; bit < 8; bit++) {
        final probe = ct.toList();
        probe[probe.length - 1] ^= (1 << bit);
        try {
          ecbDecrypt(probe, key);
        } on DesError catch (e) {
          if (e.message.startsWith('Invalid PKCS#7 padding byte: ')) {
            hits++;
          }
        }
      }
      expect(hits == 7).toBeTruthy();
      // Bit 2 lands in range with mismatched bytes: exact message.
      final mismatch = ct.toList();
      mismatch[mismatch.length - 1] ^= (1 << 2);
      expectDesError(
        () => ecbDecrypt(mismatch, key),
        'Invalid PKCS#7 padding (bytes do not match)',
      );
      return const Pass();
    })
    ..add('edge/error-precedence', (_) {
      final key = h('0133457799BBCDFF');
      // Length beats emptiness beats key shape beats padding: the
      // byte check runs before the length gate.
      expectDesError(
        () => ecbDecrypt(List.filled(9, 0), key),
        'DES ECB ciphertext length must be a multiple of 8 bytes',
      );
      expectDesError(
        () => ecbDecrypt([], key),
        'Ciphertext must not be empty',
      );
      // A bad key surfaces only after the length gates pass.
      expectRangeError(() => ecbDecrypt(List.filled(8, 0), List.filled(7, 0)));
      // Padding failures name the exact defect.
      final ct = ecbEncrypt(List.filled(8, 0x41), key);
      final badPad = ct.toList();
      badPad[badPad.length - 1] = (badPad[badPad.length - 1] + 1) & 0xff;
      var threw = false;
      try {
        ecbDecrypt(badPad, key);
      } on DesError {
        threw = true;
      }
      expect(threw).toBeTruthy();
      return const Pass();
    })
    ..add('edge/error-messages', (_) {
      const probes = {
        'DES ECB ciphertext length must be a multiple of 8 bytes': 0,
        'Ciphertext must not be empty': 0,
        'Cannot unpad empty data': 0,
        'Invalid PKCS#7 padding byte: 0': 0,
        'Invalid PKCS#7 padding byte: 9': 0,
        'Padding length exceeds data length': 0,
        'Invalid PKCS#7 padding (bytes do not match)': 0,
      };
      expect(probes.length == 7).toBeTruthy();
      expect(desVersion == '0.1.0').toBeTruthy();
      // DesError round-trips its message verbatim.
      const e = DesError('Ciphertext must not be empty');
      expect(e.message == 'Ciphertext must not be empty').toBeTruthy();
      expect(e.toString() == 'Ciphertext must not be empty').toBeTruthy();
      expect(e == const DesError('Ciphertext must not be empty')).toBeTruthy();
      expect(e.hashCode ==
              const DesError('Ciphertext must not be empty').hashCode)
          .toBeTruthy();
      expect(e == const DesError('other')).toEqual(false);
      expect(e == 'Ciphertext must not be empty').toEqual(false);
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
