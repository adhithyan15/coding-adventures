import 'dart:io';

import 'package:coding_adventures_atbash_cipher/atbash_cipher.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('encrypt/matches-classic-hello-vector', (_) {
      expect(encrypt('HELLO')).toBe('SVOOL');
      return const Pass();
    })
    ..add('encrypt/reverses-both-complete-ascii-alphabets', (_) {
      expect(encrypt('ABCDEFGHIJKLMNOPQRSTUVWXYZ'))
          .toBe('ZYXWVUTSRQPONMLKJIHGFEDCBA');
      expect(encrypt('abcdefghijklmnopqrstuvwxyz'))
          .toBe('zyxwvutsrqponmlkjihgfedcba');
      return const Pass();
    })
    ..add('encrypt/preserves-case-punctuation-digits-and-whitespace', (_) {
      expect(encrypt('Hello, World! 123\n')).toBe('Svool, Dliow! 123\n');
      return const Pass();
    })
    ..add('encrypt/passes-non-ascii-and-nul-unchanged', (_) {
      expect(encrypt('café Ελληνικά 😀\u0000')).toBe('xzué Ελληνικά 😀\u0000');
      return const Pass();
    })
    ..add('encrypt/handles-empty-input', (_) {
      expect(encrypt('')).toBe('');
      return const Pass();
    })
    ..add('decrypt/uses-same-substitution-as-encrypt', (_) {
      expect(decrypt('Svool, Dliow!')).toBe('Hello, World!');
      return const Pass();
    })
    ..add('decrypt/is-an-involution-over-representative-text', (_) {
      const original = 'The Quick Brown Fox jumps over 13 lazy dogs. 😀';
      expect(decrypt(encrypt(original))).toBe(original);
      expect(encrypt(encrypt(original))).toBe(original);
      return const Pass();
    })
    ..add('decrypt/maps-middle-letters-across-alphabet-boundary', (_) {
      expect(decrypt('NMnm')).toBe('MNmn');
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
