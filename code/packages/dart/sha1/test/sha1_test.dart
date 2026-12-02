import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_sha1/coding_adventures_sha1.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

List<int> a(String s) => utf8.encode(s);

Future<void> main(List<String> args) async {
  final suite = Suite()
    // =========================================================================
    // FIPS 180-4 / RFC 3174 known-answer vectors
    // =========================================================================
    ..add('known_answer_vectors/empty_string', (ctx) {
      expect(
        hexString(a('')),
      ).toEqual('da39a3ee5e6b4b0d3255bfef95601890afd80709');
      return const Pass();
    })
    ..add('known_answer_vectors/abc', (ctx) {
      expect(
        hexString(a('abc')),
      ).toEqual('a9993e364706816aba3e25717850c26c9cd0d89d');
      return const Pass();
    })
    ..add('known_answer_vectors/448_bit_message_56_bytes', (ctx) {
      const msg = 'abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq';
      expect(msg.length).toEqual(56);
      expect(
        hexString(a(msg)),
      ).toEqual('84983e441c3bd26ebaae4aa1f95129e5e54670f1');
      return const Pass();
    })
    ..add('known_answer_vectors/one_million_a', (ctx) {
      final data = List<int>.filled(1000000, 0x61);
      expect(
        hexString(data),
      ).toEqual('34aa973cd4c4daa4f61eeb2bdbad27316534016f');
      return const Pass();
    })
    // =========================================================================
    // Output format
    // =========================================================================
    ..add('output_format/digest_is_always_20_bytes', (ctx) {
      expect(sum1(a('')).length).toEqual(20);
      expect(sum1(a('hello world')).length).toEqual(20);
      expect(sum1(List<int>.filled(1000, 0)).length).toEqual(20);
      return const Pass();
    })
    ..add('output_format/digest_is_Uint8List', (ctx) {
      expect(sum1(a('abc'))).toBeInstanceOf<Uint8List>();
      return const Pass();
    })
    ..add('output_format/hex_string_is_40_lowercase_hex_chars', (ctx) {
      final h = hexString(a('abc'));
      expect(h.length).toEqual(40);
      expect(RegExp(r'^[0-9a-f]{40}$').hasMatch(h)).toBeTruthy();
      return const Pass();
    })
    // =========================================================================
    // Core properties
    // =========================================================================
    ..add('properties/deterministic', (ctx) {
      expect(sum1(a('hello'))).toEqual(sum1(a('hello')));
      return const Pass();
    })
    ..add('properties/avalanche_one_char_change_flips_many_bits', (ctx) {
      final h1 = sum1(a('hello'));
      final h2 = sum1(a('helo'));
      expect(h1).not.toEqual(h2);
      var bits = 0;
      for (var i = 0; i < 20; i++) {
        var x = h1[i] ^ h2[i];
        while (x != 0) {
          bits += x & 1;
          x >>= 1;
        }
      }
      expect(bits).toBeGreaterThan(30);
      return const Pass();
    })
    ..add('properties/null_byte_differs_from_empty_message', (ctx) {
      expect(sum1([0x00])).not.toEqual(sum1(a('')));
      return const Pass();
    })
    ..add('properties/every_single_byte_value_hashes_distinctly', (ctx) {
      final seen = <String>{};
      for (var i = 0; i <= 255; i++) {
        seen.add(hexString([i]));
      }
      expect(seen.length).toEqual(256);
      return const Pass();
    })
    // =========================================================================
    // Padding / block boundaries
    // =========================================================================
    ..add('block_boundaries/lengths_give_20_byte_digests', (ctx) {
      for (final n in [0, 55, 56, 63, 64, 127, 128]) {
        expect(sum1(List<int>.filled(n, 0)).length).toEqual(20);
      }
      return const Pass();
    })
    ..add('block_boundaries/55_and_56_bytes_differ', (ctx) {
      expect(
        sum1(List<int>.filled(55, 0)),
      ).not.toEqual(sum1(List<int>.filled(56, 0)));
      return const Pass();
    })
    ..add('block_boundaries/all_seven_boundary_sizes_are_distinct', (ctx) {
      final seen = <String>{};
      for (final n in [0, 55, 56, 63, 64, 127, 128]) {
        seen.add(hexString(List<int>.filled(n, 0)));
      }
      expect(seen.length).toEqual(7);
      return const Pass();
    })
    // =========================================================================
    // Streaming hasher
    // =========================================================================
    ..add('sha1_digest/single_write_matches_one_shot', (ctx) {
      final h = Sha1Digest()..update(a('abc'));
      expect(h.sum1()).toEqual(sum1(a('abc')));
      return const Pass();
    })
    ..add('sha1_digest/split_mid_message_matches_one_shot', (ctx) {
      final h = Sha1Digest()
        ..update(a('ab'))
        ..update(a('c'));
      expect(h.sum1()).toEqual(sum1(a('abc')));
      return const Pass();
    })
    ..add('sha1_digest/split_on_block_boundary_matches_one_shot', (ctx) {
      final data = List<int>.filled(128, 0);
      final h = Sha1Digest()
        ..update(data.sublist(0, 64))
        ..update(data.sublist(64));
      expect(h.sum1()).toEqual(sum1(data));
      return const Pass();
    })
    ..add('sha1_digest/byte_at_a_time_matches_one_shot', (ctx) {
      final data = List<int>.generate(100, (i) => i);
      final h = Sha1Digest();
      for (final b in data) {
        h.update([b]);
      }
      expect(h.sum1()).toEqual(sum1(data));
      return const Pass();
    })
    ..add('sha1_digest/empty_stream_matches_empty_one_shot', (ctx) {
      expect(Sha1Digest().sum1()).toEqual(sum1(a('')));
      return const Pass();
    })
    ..add('sha1_digest/sum1_is_non_destructive_and_can_continue', (ctx) {
      final h = Sha1Digest()..update(a('hello'));
      final d1 = h.sum1();
      expect(d1).toEqual(h.sum1());
      h.update(a(' world'));
      expect(h.sum1()).toEqual(sum1(a('hello world')));
      expect(d1).toEqual(sum1(a('hello')));
      return const Pass();
    })
    ..add('sha1_digest/hexDigest_matches_hexString', (ctx) {
      final h = Sha1Digest()..update(a('abc'));
      expect(h.hexDigest()).toEqual(hexString(a('abc')));
      return const Pass();
    })
    ..add('sha1_digest/cloneDigest_produces_independent_copy', (ctx) {
      final h = Sha1Digest()..update(a('ab'));
      final h2 = h.cloneDigest();
      h2.update(a('c'));
      h.update(a('x'));
      expect(h2.sum1()).toEqual(sum1(a('abc')));
      expect(h.sum1()).toEqual(sum1(a('abx')));
      return const Pass();
    })
    ..add('sha1_digest/one_million_a_streamed_in_two_halves', (ctx) {
      final data = List<int>.filled(1000000, 0x61);
      final h = Sha1Digest()
        ..update(data.sublist(0, 500000))
        ..update(data.sublist(500000));
      expect(
        h.hexDigest(),
      ).toEqual('34aa973cd4c4daa4f61eeb2bdbad27316534016f');
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
