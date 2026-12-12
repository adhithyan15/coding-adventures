import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_md5/coding_adventures_md5.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

List<int> _a(String s) => utf8.encode(s);

Future<void> main(List<String> args) async {
  final suite = Suite();

  // ==========================================================================
  // RFC 1321 Appendix A.5 known-answer vectors
  // ==========================================================================
  const rfcVectors = <(String, String, String)>[
    ('empty', '', 'd41d8cd98f00b204e9800998ecf8427e'),
    ('a', 'a', '0cc175b9c0f1b6a831c399e269772661'),
    ('abc', 'abc', '900150983cd24fb0d6963f7d28e17f72'),
    ('message-digest', 'message digest', 'f96b697d7cb7938d525a2f31aaf161d0'),
    (
      'lowercase-alphabet',
      'abcdefghijklmnopqrstuvwxyz',
      'c3fcd3d76192e4007dfb496cca67e13b',
    ),
    (
      'alphanumeric',
      'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789',
      'd174ab98d277d9f5a5611c2c9f419d9f',
    ),
    (
      'digits-80',
      '12345678901234567890123456789012345678901234567890123456789012345678901234567890',
      '57edf4a22be3c955ac49da2e2107b67a',
    ),
  ];
  for (final (slug, input, expected) in rfcVectors) {
    suite.add('rfc-1321/$slug', (ctx) {
      expect(hexString(_a(input))).toBe(expected);
      return const Pass();
    });
  }

  suite
    // ========================================================================
    // Little-endian byte order (MD5's defining quirk)
    // ========================================================================
    ..add('little-endian/digest-of-a-has-expected-le-byte-order', (ctx) {
      final d = sumMd5(_a('a'));
      expect(d[0]).toBe(0x0c);
      expect(d[1]).toBe(0xc1);
      expect(d[2]).toBe(0x75);
      expect(d[3]).toBe(0xb9);
      return const Pass();
    })
    ..add('little-endian/bytes-0x00-to-0xff-hash-to-known-digest', (ctx) {
      final data = List<int>.generate(256, (i) => i);
      expect(hexString(data)).toBe('e2c865db4162bed963bfaa9ef6ac18f0');
      return const Pass();
    })
    // ========================================================================
    // Output format
    // ========================================================================
    ..add('output-format/digest-is-always-16-bytes', (ctx) {
      expect(sumMd5(_a('')).length).toBe(16);
      expect(sumMd5(_a('hello world')).length).toBe(16);
      expect(sumMd5(List<int>.filled(1000, 0)).length).toBe(16);
      return const Pass();
    })
    ..add('output-format/digest-is-uint8list', (ctx) {
      expect(sumMd5(_a('abc'))).toBeInstanceOf<Uint8List>();
      return const Pass();
    })
    ..add('output-format/hex-string-is-32-lowercase-hex-chars', (ctx) {
      final h = hexString(_a('abc'));
      expect(h.length).toBe(32);
      expect(RegExp(r'^[0-9a-f]{32}$').hasMatch(h)).toBeTruthy();
      return const Pass();
    })
    // ========================================================================
    // Core properties
    // ========================================================================
    ..add('properties/deterministic', (ctx) {
      expect(sumMd5(_a('hello'))).toEqual(sumMd5(_a('hello')));
      return const Pass();
    })
    ..add('properties/avalanche-one-char-change-flips-many-bits', (ctx) {
      final h1 = sumMd5(_a('hello'));
      final h2 = sumMd5(_a('helo'));
      expect(h1).not.toEqual(h2);
      var bits = 0;
      for (var i = 0; i < 16; i++) {
        var x = h1[i] ^ h2[i];
        while (x != 0) {
          bits += x & 1;
          x >>= 1;
        }
      }
      expect(bits).toBeGreaterThan(20);
      return const Pass();
    })
    ..add('properties/null-byte-differs-from-empty-message', (ctx) {
      expect(sumMd5([0x00])).not.toEqual(sumMd5(_a('')));
      return const Pass();
    })
    ..add('properties/every-single-byte-value-hashes-distinctly', (ctx) {
      final seen = <String>{};
      for (var i = 0; i <= 255; i++) {
        seen.add(hexString([i]));
      }
      expect(seen.length).toBe(256);
      return const Pass();
    })
    // ========================================================================
    // Padding / block boundaries
    // ========================================================================
    ..add('block-boundaries/lengths-0-55-56-63-64-127-128-give-16-bytes', (
      ctx,
    ) {
      for (final n in [0, 55, 56, 63, 64, 127, 128]) {
        expect(sumMd5(List<int>.filled(n, 0)).length).toBe(16);
      }
      return const Pass();
    })
    ..add('block-boundaries/55-and-56-bytes-differ', (ctx) {
      expect(sumMd5(List<int>.filled(55, 0)))
          .not
          .toEqual(sumMd5(List<int>.filled(56, 0)));
      return const Pass();
    })
    ..add('block-boundaries/all-seven-boundary-sizes-distinct', (ctx) {
      final seen = <String>{};
      for (final n in [0, 55, 56, 63, 64, 127, 128]) {
        seen.add(hexString(List<int>.filled(n, 0)));
      }
      expect(seen.length).toBe(7);
      return const Pass();
    })
    // ========================================================================
    // Streaming hasher
    // ========================================================================
    ..add('md5-digest/single-write-matches-one-shot', (ctx) {
      final h = Md5Digest()..update(_a('abc'));
      expect(h.sumMd5()).toEqual(sumMd5(_a('abc')));
      return const Pass();
    })
    ..add('md5-digest/split-mid-message-matches-one-shot', (ctx) {
      final h = Md5Digest()
        ..update(_a('ab'))
        ..update(_a('c'));
      expect(h.sumMd5()).toEqual(sumMd5(_a('abc')));
      return const Pass();
    })
    ..add('md5-digest/split-on-block-boundary-matches-one-shot', (ctx) {
      final data = List<int>.filled(128, 0);
      final h = Md5Digest()
        ..update(data.sublist(0, 64))
        ..update(data.sublist(64));
      expect(h.sumMd5()).toEqual(sumMd5(data));
      return const Pass();
    })
    ..add('md5-digest/byte-at-a-time-matches-one-shot', (ctx) {
      final data = List<int>.generate(100, (i) => i);
      final h = Md5Digest();
      for (final b in data) {
        h.update([b]);
      }
      expect(h.sumMd5()).toEqual(sumMd5(data));
      return const Pass();
    })
    ..add('md5-digest/empty-stream-matches-empty-one-shot', (ctx) {
      expect(Md5Digest().sumMd5()).toEqual(sumMd5(_a('')));
      return const Pass();
    })
    ..add('md5-digest/sum-md5-is-non-destructive-and-can-continue', (ctx) {
      final h = Md5Digest()..update(_a('hello'));
      final d1 = h.sumMd5();
      expect(d1).toEqual(h.sumMd5());
      h.update(_a(' world'));
      expect(h.sumMd5()).toEqual(sumMd5(_a('hello world')));
      expect(d1).toEqual(sumMd5(_a('hello')));
      return const Pass();
    })
    ..add('md5-digest/hex-digest-matches-hex-string', (ctx) {
      final h = Md5Digest()..update(_a('abc'));
      expect(h.hexDigest()).toBe(hexString(_a('abc')));
      return const Pass();
    })
    ..add('md5-digest/clone-digest-produces-independent-copy', (ctx) {
      final h = Md5Digest()..update(_a('ab'));
      final h2 = h.cloneDigest();
      h2.update(_a('c'));
      h.update(_a('x'));
      expect(h2.sumMd5()).toEqual(sumMd5(_a('abc')));
      expect(h.sumMd5()).toEqual(sumMd5(_a('abx')));
      return const Pass();
    })
    ..add('md5-digest/one-million-a-streamed-in-two-halves', (ctx) {
      final data = List<int>.filled(1000000, 0x61);
      final h = Md5Digest()
        ..update(data.sublist(0, 500000))
        ..update(data.sublist(500000));
      expect(h.sumMd5()).toEqual(sumMd5(data));
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
