import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_sha256/coding_adventures_sha256.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

List<int> a(String s) => utf8.encode(s);

Future<void> main(List<String> args) async {
  final suite = Suite()
    // =========================================================================
    // FIPS 180-4 known-answer test vectors
    // =========================================================================
    ..add('fips_180_4_vectors/empty_string', (ctx) {
      expect(sha256Hex(a(''))).toEqual(
        'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
      );
      return const Pass();
    })
    ..add('fips_180_4_vectors/abc', (ctx) {
      expect(sha256Hex(a('abc'))).toEqual(
        'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
      );
      return const Pass();
    })
    ..add('fips_180_4_vectors/448_bit_message_56_bytes', (ctx) {
      const msg = 'abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq';
      expect(msg.length).toEqual(56);
      expect(sha256Hex(a(msg))).toEqual(
        '248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1',
      );
      return const Pass();
    })
    ..add('fips_180_4_vectors/one_million_a', (ctx) {
      final data = List<int>.filled(1000000, 0x61);
      expect(sha256Hex(data)).toEqual(
        'cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0',
      );
      return const Pass();
    })
    // =========================================================================
    // Output format
    // =========================================================================
    ..add('output_format/digest_is_always_32_bytes', (ctx) {
      expect(sha256(a('')).length).toEqual(32);
      expect(sha256(a('hello world')).length).toEqual(32);
      expect(sha256(List<int>.filled(1000, 0)).length).toEqual(32);
      return const Pass();
    })
    ..add('output_format/digest_is_Uint8List_of_byte_values', (ctx) {
      final d = sha256(a('abc'));
      expect(d).toBeInstanceOf<Uint8List>();
      expect(d.every((b) => b >= 0 && b <= 255)).toBeTruthy();
      return const Pass();
    })
    ..add('output_format/hex_string_is_64_lowercase_hex_chars', (ctx) {
      final h = sha256Hex(a('abc'));
      expect(h.length).toEqual(64);
      expect(RegExp(r'^[0-9a-f]{64}$').hasMatch(h)).toBeTruthy();
      return const Pass();
    })
    // =========================================================================
    // Core properties
    // =========================================================================
    ..add('properties/deterministic', (ctx) {
      expect(sha256(a('hello'))).toEqual(sha256(a('hello')));
      return const Pass();
    })
    ..add('properties/avalanche_one_char_change_flips_many_bits', (ctx) {
      final h1 = sha256(a('hello'));
      final h2 = sha256(a('helo'));
      expect(h1).not.toEqual(h2);
      var bits = 0;
      for (var i = 0; i < 32; i++) {
        var x = h1[i] ^ h2[i];
        while (x != 0) {
          bits += x & 1;
          x >>= 1;
        }
      }
      expect(bits).toBeGreaterThan(40);
      return const Pass();
    })
    ..add('properties/null_byte_differs_from_empty_message', (ctx) {
      expect(sha256([0x00])).not.toEqual(sha256(a('')));
      return const Pass();
    })
    ..add('properties/every_single_byte_value_hashes_distinctly', (ctx) {
      final seen = <String>{};
      for (var i = 0; i <= 255; i++) {
        seen.add(sha256Hex([i]));
      }
      expect(seen.length).toEqual(256);
      return const Pass();
    })
    // =========================================================================
    // Padding / block boundaries
    // =========================================================================
    ..add('block_boundaries/lengths_produce_32_byte_digests', (ctx) {
      for (final n in [55, 56, 63, 64, 127, 128]) {
        expect(sha256(List<int>.filled(n, 0)).length).toEqual(32);
      }
      return const Pass();
    })
    ..add('block_boundaries/55_and_56_bytes_differ', (ctx) {
      expect(
        sha256(List<int>.filled(55, 0)),
      ).not.toEqual(sha256(List<int>.filled(56, 0)));
      return const Pass();
    })
    ..add('block_boundaries/all_six_boundary_sizes_are_distinct', (ctx) {
      final seen = <String>{};
      for (final n in [55, 56, 63, 64, 127, 128]) {
        seen.add(sha256Hex(List<int>.filled(n, 0)));
      }
      expect(seen.length).toEqual(6);
      return const Pass();
    })
    // =========================================================================
    // Streaming hasher
    // =========================================================================
    ..add('sha256_hasher/single_write_matches_one_shot', (ctx) {
      final h = Sha256Hasher()..update(a('abc'));
      expect(h.digest()).toEqual(sha256(a('abc')));
      return const Pass();
    })
    ..add('sha256_hasher/split_mid_message_matches_one_shot', (ctx) {
      final h = Sha256Hasher()
        ..update(a('ab'))
        ..update(a('c'));
      expect(h.digest()).toEqual(sha256(a('abc')));
      return const Pass();
    })
    ..add('sha256_hasher/split_on_block_boundary_matches_one_shot', (ctx) {
      final data = List<int>.filled(128, 0);
      final h = Sha256Hasher()
        ..update(data.sublist(0, 64))
        ..update(data.sublist(64));
      expect(h.digest()).toEqual(sha256(data));
      return const Pass();
    })
    ..add('sha256_hasher/byte_at_a_time_matches_one_shot', (ctx) {
      final data = List<int>.generate(100, (i) => i);
      final h = Sha256Hasher();
      for (final b in data) {
        h.update([b]);
      }
      expect(h.digest()).toEqual(sha256(data));
      return const Pass();
    })
    ..add('sha256_hasher/empty_stream_matches_empty_one_shot', (ctx) {
      expect(Sha256Hasher().digest()).toEqual(sha256(a('')));
      return const Pass();
    })
    ..add('sha256_hasher/digest_is_non_destructive_and_repeatable', (ctx) {
      final h = Sha256Hasher()..update(a('abc'));
      expect(h.digest()).toEqual(h.digest());
      h.update(a('d'));
      expect(h.digest()).toEqual(sha256(a('abcd')));
      return const Pass();
    })
    ..add('sha256_hasher/hexDigest_matches_sha256Hex', (ctx) {
      final h = Sha256Hasher()..update(a('abc'));
      expect(h.hexDigest()).toEqual(sha256Hex(a('abc')));
      return const Pass();
    })
    ..add('sha256_hasher/cloneHasher_produces_independent_copy', (ctx) {
      final h = Sha256Hasher()..update(a('ab'));
      final h2 = h.cloneHasher();
      h2.update(a('c'));
      h.update(a('x'));
      expect(h2.digest()).toEqual(sha256(a('abc')));
      expect(h.digest()).toEqual(sha256(a('abx')));
      return const Pass();
    })
    ..add('sha256_hasher/one_million_a_streamed_in_two_halves', (ctx) {
      final data = List<int>.filled(1000000, 0x61);
      final h = Sha256Hasher()
        ..update(data.sublist(0, 500000))
        ..update(data.sublist(500000));
      expect(h.hexDigest()).toEqual(
        'cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0',
      );
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
