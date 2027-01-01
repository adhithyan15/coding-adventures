import 'dart:math';

import 'package:coding_adventures_barcode_1d/barcode_1d.dart';
import 'package:coding_adventures_paint_vm_ascii/coding_adventures_paint_vm_ascii.dart'
    show AsciiOptions;
import 'package:test/test.dart';

String _describeSealed(Barcode1DError error) => switch (error) {
      UnsupportedSymbologyError() => 'unsupportedSymbology',
      InputTooLargeError() => 'inputTooLarge',
      EncoderFailureError() => 'encoderFailure',
      LayoutFailureError() => 'layoutFailure',
      AsciiBackendFailureError() => 'asciiBackendFailure',
    };

void main() {
  group('Standing Rule #20 sealed errors and facade API', () {
    test('all error variants are closed and payload-blind', () {
      const variants = <Barcode1DError>[
        UnsupportedSymbologyError(),
        InputTooLargeError(),
        EncoderFailureError(Symbology.code39),
        LayoutFailureError(),
        AsciiBackendFailureError(),
      ];
      for (final err in variants) {
        expect(err.toString(), startsWith('$exceptionPrefix[${err.code}]: '));
        expect(_describeSealed(err), equals(err.kind.name));
      }
      expect(currentBackend, equals('ascii'));
      expect(packageVersion, equals('0.1.0'));
    });

    test('renderAscii and renderAsciiWithOptions succeed', () {
      final defaultText = renderAscii('HELLO');
      expect(defaultText, contains('\n'));
      final customText = renderAsciiWithOptions(
        'HELLO',
        const AsciiOptions(scaleX: 4, scaleY: 16),
        const Barcode1DOptions(symbology: Symbology.code128),
      );
      expect(customText, contains('\n'));
    });
  });

  group('5-Class Security Showcase', () {
    test(
        '1. ASCII-only normalization rejects Kelvin lookalike U+212A and lone surrogates',
        () {
      expect(
        () => normalizeSymbology('upca\u212a'),
        throwsA(isA<UnsupportedSymbologyError>()),
      );
      expect(
        () => normalizeSymbology('code39\uD800'),
        throwsA(isA<UnsupportedSymbologyError>()),
      );
      expect(
        () => buildSceneForSymbology('code39', 'HELLO\uD800'),
        throwsA(isA<EncoderFailureError>()),
      );
      expect(normalizeSymbology('  CODE-128  '), equals(Symbology.code128));
    });

    test('2. input length bounds reject oversized symbology and payload', () {
      expect(
        () => normalizeSymbology('a' * (maxSymbologyNameLength + 1)),
        throwsA(isA<InputTooLargeError>()),
      );
      expect(
        () => buildScene('0' * (maxBarcodeDataLength + 1)),
        throwsA(isA<InputTooLargeError>()),
      );
    });

    test('3. zero payload reflection on wrapped sibling errors', () {
      const canary = 'CANARY_BARCODE_SECRET_7766';
      for (final action in [
        () => normalizeSymbology(canary),
        () => buildSceneForSymbology('code39', '$canary!'),
        () => buildSceneForSymbology('codabar', canary),
      ]) {
        try {
          action();
          fail('Expected Barcode1DError');
        } on Barcode1DError catch (err) {
          expect(err.message.contains(canary), isFalse);
          expect(err.toString().contains(canary), isFalse);
        }
      }
    });

    test('4. default codabar guards and state isolation across calls', () {
      final s1 = buildSceneForSymbology('codabar', '1234');
      final s2 = buildSceneForSymbology(
        'codabar',
        '1234',
        const Barcode1DOptions(
          symbology: Symbology.codabar,
          codabarStart: 'B',
          codabarStop: 'C',
        ),
      );
      final s3 = buildSceneForSymbology('codabar', '1234');
      expect(s1.metadata['start'], equals('A'));
      expect(s1.metadata['stop'], equals('A'));
      expect(s2.metadata['start'], equals('B'));
      expect(s2.metadata['stop'], equals('C'));
      expect(s3.metadata['start'], equals('A'));
      expect(s3.metadata['stop'], equals('A'));
    });

    test('5. symbologyName round-trips every enum member', () {
      for (final sym in Symbology.values) {
        expect(normalizeSymbology(symbologyName(sym)), equals(sym));
      }
    });
  });

  group('PRNG property tests & fuzz loop', () {
    test('200-case deterministic PRNG normalization & scene tests', () {
      final rng = Random(20270107);
      const inputs = <(String, String)>[
        ('codabar', '12345'),
        ('code128', 'AB12'),
        ('code39', 'TEST'),
        ('ean13', '4006381333931'),
        ('itf', '123456'),
        ('upca', '036000291452'),
      ];
      for (var i = 0; i < 200; i += 1) {
        final (sym, data) = inputs[rng.nextInt(inputs.length)];
        final variant = rng.nextBool() ? sym.toUpperCase() : ' $sym ';
        final scene = buildSceneForSymbology(variant, data);
        expect(scene.width, greaterThan(0));
        expect(scene.height, greaterThan(0));
        expect(scene.instructions, isNotEmpty);
      }
    });

    test('10,000-iteration deterministic fuzz loop', () {
      final rng = Random(646464);
      const alphabet = <String>[
        'c',
        'o',
        'd',
        'e',
        '1',
        '2',
        '8',
        '-',
        '_',
        ' ',
        'A',
        'Z',
        '\u212a',
        '!',
      ];
      for (var i = 0; i < 10000; i += 1) {
        final len = rng.nextInt(14);
        final sb = StringBuffer();
        for (var j = 0; j < len; j += 1) {
          sb.write(alphabet[rng.nextInt(alphabet.length)]);
        }
        try {
          normalizeSymbology(sb.toString());
        } on Barcode1DError catch (err) {
          expect(err.code, isNotEmpty);
        }
      }
    });
  });
}
