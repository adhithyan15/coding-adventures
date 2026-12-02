import 'dart:io';

import 'package:coding_adventures_caesar_cipher/coding_adventures_caesar_cipher.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    // =========================================================================
    // encrypt
    // =========================================================================
    ..add('encrypt/shifts_uppercase_forward', (_) {
      expect(encrypt('HELLO', 3)).toBe('KHOOR');
      return const Pass();
    })
    ..add('encrypt/shifts_lowercase_forward_and_preserves_case', (_) {
      expect(encrypt('hello', 3)).toBe('khoor');
      expect(encrypt('Hello, World!', 3)).toBe('Khoor, Zruog!');
      return const Pass();
    })
    ..add('encrypt/leaves_non_alphabetic_characters_unchanged', (_) {
      expect(encrypt('abc XYZ 123!', 0)).toBe('abc XYZ 123!');
      expect(encrypt('a-b-c', 1)).toBe('b-c-d');
      return const Pass();
    })
    ..add('encrypt/shift_0_and_shift_26_are_the_identity', (_) {
      expect(encrypt('The Quick Brown Fox', 0)).toBe('The Quick Brown Fox');
      expect(encrypt('The Quick Brown Fox', 26)).toBe('The Quick Brown Fox');
      return const Pass();
    })
    ..add('encrypt/wraps_around_the_end_of_the_alphabet', (_) {
      expect(encrypt('XYZ', 3)).toBe('ABC');
      expect(encrypt('xyz', 3)).toBe('abc');
      return const Pass();
    })
    ..add('encrypt/handles_negative_shifts_via_normalisation', (_) {
      expect(encrypt('ABC', -1)).toBe('ZAB');
      expect(encrypt('ABC', -1)).toBe(encrypt('ABC', 25));
      return const Pass();
    })
    ..add('encrypt/handles_large_shifts', (_) {
      expect(encrypt('ABC', 29)).toBe(encrypt('ABC', 3));
      expect(encrypt('ABC', 52)).toBe('ABC');
      return const Pass();
    })
    ..add('encrypt/passes_non_ascii_characters_through_unchanged', (_) {
      // c→h, a→f, f→k; 'é', '🎉', 'Ω' are non-ASCII and pass through unchanged.
      expect(encrypt('café 🎉 Ω', 5)).toBe('hfké 🎉 Ω');
      return const Pass();
    })
    // =========================================================================
    // decrypt
    // =========================================================================
    ..add('decrypt/inverts_encrypt', (_) {
      expect(decrypt('KHOOR', 3)).toBe('HELLO');
      return const Pass();
    })
    ..add('decrypt/round_trips_for_a_range_of_shifts', (_) {
      const original = 'Attack at dawn! (meet by the OLD oak, 5pm)';
      for (var shift = -30; shift <= 30; shift++) {
        expect(decrypt(encrypt(original, shift), shift)).toBe(original);
      }
      return const Pass();
    })
    // =========================================================================
    // rot13
    // =========================================================================
    ..add('rot13/matches_known_values', (_) {
      expect(rot13('Hello')).toBe('Uryyb');
      expect(rot13('123!')).toBe('123!');
      return const Pass();
    })
    ..add('rot13/is_its_own_inverse', (_) {
      const text = 'The Quick Brown Fox jumps over 13 lazy dogs.';
      expect(rot13(rot13(text))).toBe(text);
      return const Pass();
    })
    ..add('rot13/equals_encrypt_with_shift_13', (_) {
      const text = 'Spoiler: the butler did it.';
      expect(rot13(text)).toBe(encrypt(text, 13));
      return const Pass();
    })
    // =========================================================================
    // bruteForce
    // =========================================================================
    ..add('brute_force/returns_all_25_non_trivial_shifts_in_order', (_) {
      final results = bruteForce('KHOOR');
      expect(results.length).toBe(25);
      expect(results.first.shift).toBe(1);
      expect(results.last.shift).toBe(25);
      return const Pass();
    })
    ..add('brute_force/the_correct_shift_appears_among_candidates', (_) {
      final results = bruteForce('KHOOR');
      expect(results[2].shift).toBe(3); // index 2 → shift 3
      expect(results[2].plaintext).toBe('HELLO');
      return const Pass();
    })
    ..add('brute_force/brute_force_result_has_value_equality', (_) {
      expect(const BruteForceResult(3, 'HELLO') ==
              const BruteForceResult(3, 'HELLO'))
          .toBeTruthy();
      expect(const BruteForceResult(3, 'HELLO') ==
              const BruteForceResult(4, 'HELLO'))
          .toBeFalsy();
      return const Pass();
    })
    // =========================================================================
    // frequencyAnalysis
    // =========================================================================
    ..add('frequency_analysis/recovers_the_shift_from_a_longer_ciphertext',
        (_) {
      final r =
          frequencyAnalysis('WKH TXLFN EURZQ IRA MXPSV RYHU WKH ODCB GRJ');
      expect(r.shift).toBe(3);
      expect(r.plaintext).toBe('THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG');
      return const Pass();
    })
    ..add('frequency_analysis/round_trips_against_encrypt_for_real_english',
        (_) {
      const plaintext =
          'To be or not to be that is the question whether tis nobler';
      final r = frequencyAnalysis(encrypt(plaintext, 7));
      expect(r.shift).toBe(7);
      expect(r.plaintext).toBe(plaintext);
      return const Pass();
    })
    ..add('frequency_analysis/falls_back_to_shift_1_when_no_letter_signal',
        (_) {
      final r = frequencyAnalysis('12345 !!! ???');
      expect(r.shift).toBe(1);
      expect(r.plaintext).toBe('12345 !!! ???');
      return const Pass();
    })
    // =========================================================================
    // englishFrequencies
    // =========================================================================
    ..add('english_frequencies/has_26_entries_that_sum_to_approximately_1_0',
        (_) {
      expect(englishFrequencies.length).toBe(26);
      final sum = englishFrequencies.fold<double>(0, (a, b) => a + b);
      expect((sum - 1.0).abs()).toBeLessThanOrEqual(0.01);
      return const Pass();
    })
    ..add('english_frequencies/e_is_the_most_common_and_z_the_least', (_) {
      final maxFreq = englishFrequencies.reduce((a, b) => a > b ? a : b);
      final minFreq = englishFrequencies.reduce((a, b) => a < b ? a : b);
      expect(englishFrequencies[4]).toBe(maxFreq); // E
      expect(englishFrequencies[25]).toBe(minFreq); // Z
      return const Pass();
    })
    // =========================================================================
    // SEC-010: integer extremes
    // =========================================================================
    //
    // decrypt used to be encrypt(text, -shift). On the Dart VM (the platform
    // this package tests on) an int is a signed 64-bit value, so -minInt64
    // wraps back to minInt64 and the "undo" shifted the wrong way: wrong
    // plaintext, no error. (Compiled to JavaScript, ints are doubles and behave
    // differently; this package targets the VM.)
    //
    // By hand: 2^63 mod 26 = 8, so minInt64 is congruent to -8 = +18 (mod 26).
    // Undoing it shifts by -18 = +8, so "ABC" must decrypt to "IJK".
    ..add('integer_extremes/decrypt_with_the_minimum_64_bit_shift_is_correct',
        (_) {
      const int64Min = -9223372036854775808;
      expect(decrypt('ABC', int64Min)).toBe('IJK');
      expect(decrypt('abc', int64Min)).toBe('ijk');
      return const Pass();
    })
    ..add('integer_extremes/decrypt_inverts_encrypt_at_integer_extremes', (_) {
      const int64Min = -9223372036854775808;
      const int64Max = 9223372036854775807;
      const text = 'Hello, World! xyz XYZ';
      for (final shift in [int64Min, int64Min + 1, -1, 0, 25, 26, int64Max]) {
        expect(decrypt(encrypt(text, shift), shift)).toBe(text);
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
