/// Edge tests for `coding_adventures_tls13_hkdf_label`:
/// constants, equality, borrow aliasing, check order, and
/// composed renderings.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:test/test.dart';

Uint8List utf8Bytes(String text) => Uint8List.fromList(text.codeUnits);

void main() {
  group('edges', () {
    test('constants pin the rfc bounds', () {
      expect(tls13LabelPrefix, utf8Bytes('tls13 '));
      expect(tls13LabelPrefix.length, 6);
      expect(minLabelLength, 1);
      expect(maxLabelLength, 249);
      expect(maxContextLength, 255);
      expect(maxEncodedLength, 514);
      expect(maxEncodedLength, 2 + 1 + 255 + 1 + 255);
    });

    test('output lengths outside u16 throw argument errors', () {
      for (final bad in [-1, 65536, 1 << 40, -(1 << 40)]) {
        expect(
          () => HkdfLabel(bad, utf8Bytes('key'), Uint8List(0)),
          throwsA(isA<ArgumentError>()),
        );
      }
      expect(
        HkdfLabel(0, utf8Bytes('key'), Uint8List(0)).outputLength,
        0,
      );
      expect(
        HkdfLabel(0xffff, utf8Bytes('key'), Uint8List(0)).outputLength,
        0xffff,
      );
    });

    test('label equality compares every field', () {
      HkdfLabel base() => HkdfLabel(16, utf8Bytes('key'), utf8Bytes('ctx'));
      expect(base(), base());
      expect(base().hashCode, base().hashCode);
      expect(base() == 'not a label', isFalse);
      expect(
        base() == HkdfLabel(17, utf8Bytes('key'), utf8Bytes('ctx')),
        isFalse,
      );
      expect(
        base() == HkdfLabel(16, utf8Bytes('kex'), utf8Bytes('ctx')),
        isFalse,
      );
      expect(
        base() == HkdfLabel(16, utf8Bytes('ke'), utf8Bytes('ctx')),
        isFalse,
      );
      expect(
        base() == HkdfLabel(16, utf8Bytes('key'), utf8Bytes('cty')),
        isFalse,
      );
      expect(
        base() == HkdfLabel(16, utf8Bytes('key'), utf8Bytes('ct')),
        isFalse,
      );
    });

    test('label and context borrows alias the inputs', () {
      final label = utf8Bytes('key');
      final context = utf8Bytes('ctx');
      final framed = HkdfLabel(16, label, context);
      expect(identical(framed.label, label), isTrue);
      expect(identical(framed.context, context), isTrue);
      label[0] = 0x5a;
      expect(framed.label[0], 0x5a);
      framed.context[0] = 0x5a;
      expect(context[0], 0x5a);
    });

    test('boundary label and context lengths', () {
      expect(
        HkdfLabel(
          16,
          Uint8List.fromList(List.filled(248, 0x6c)),
          Uint8List(0),
        ).label.length,
        248,
      );
      expect(
        HkdfLabel(
          16,
          Uint8List.fromList(List.filled(249, 0x6c)),
          Uint8List(0),
        ).label.length,
        249,
      );
      expect(
        () => HkdfLabel(
          16,
          Uint8List.fromList(List.filled(250, 0x6c)),
          Uint8List(0),
        ),
        throwsA(HkdfLabelError.labelTooLong),
      );
      expect(
        HkdfLabel(
          16,
          utf8Bytes('key'),
          Uint8List.fromList(List.filled(255, 0x63)),
        ).context.length,
        255,
      );
    });

    test('returned prefix views alias the output', () {
      final framed = HkdfLabel(16, utf8Bytes('key'), Uint8List(0));
      final output = Uint8List.fromList(List.filled(20, 0xa5));
      final prefix = framed.encode(output);
      expect(prefix.length, framed.encodedLength);
      prefix[0] = 0x5a;
      expect(output[0], 0x5a);
      output[1] = 0x5b;
      expect(prefix[1], 0x5b);
      expect(output.sublist(13), Uint8List.fromList(List.filled(7, 0xa5)));
    });

    test('composed errors compare by payload', () {
      expect(
        const OutputLengthTooLarge(),
        const OutputLengthTooLarge(),
      );
      expect(
        const OutputLengthTooLarge().hashCode,
        const OutputLengthTooLarge().hashCode,
      );
      expect(
        const FramingError(HkdfLabelError.emptyLabel),
        const FramingError(HkdfLabelError.emptyLabel),
      );
      expect(
        const FramingError(HkdfLabelError.emptyLabel).hashCode,
        const FramingError(HkdfLabelError.emptyLabel).hashCode,
      );
      expect(
        const FramingError(HkdfLabelError.emptyLabel) ==
            const FramingError(HkdfLabelError.labelTooLong),
        isFalse,
      );
      expect(
        const FramingError(HkdfLabelError.emptyLabel) ==
            const OutputLengthTooLarge(),
        isFalse,
      );
      expect(
        const ExpandError(HkdfOutputTooShort()),
        const ExpandError(HkdfOutputTooShort()),
      );
      expect(
        const ExpandError(HkdfOutputTooShort()).hashCode,
        const ExpandError(HkdfOutputTooShort()).hashCode,
      );
      expect(
        const ExpandError(HkdfOutputTooShort()) ==
            const ExpandError(HkdfInputTooLong()),
        isFalse,
      );
      expect(
        const DeriveExpandError(OutputLengthTooLarge()),
        const DeriveExpandError(OutputLengthTooLarge()),
      );
      expect(
        const DeriveExpandError(OutputLengthTooLarge()).hashCode,
        const DeriveExpandError(OutputLengthTooLarge()).hashCode,
      );
      expect(
        const DeriveExpandError(OutputLengthTooLarge()) ==
            const DeriveExpandError(
              FramingError(HkdfLabelError.emptyLabel),
            ),
        isFalse,
      );
      expect(
        const TranscriptHashLengthMismatch(expected: 32, actual: 31),
        const TranscriptHashLengthMismatch(expected: 32, actual: 31),
      );
      expect(
        const TranscriptHashLengthMismatch(expected: 32, actual: 31).hashCode,
        const TranscriptHashLengthMismatch(expected: 32, actual: 31).hashCode,
      );
      expect(
        const TranscriptHashLengthMismatch(expected: 32, actual: 31) ==
            const TranscriptHashLengthMismatch(expected: 48, actual: 31),
        isFalse,
      );
      expect(
        const TranscriptHashLengthMismatch(expected: 32, actual: 31) ==
            const TranscriptHashLengthMismatch(expected: 32, actual: 30),
        isFalse,
      );
      expect(
        const OutputLengthMismatch(expected: 32, actual: 31),
        const OutputLengthMismatch(expected: 32, actual: 31),
      );
      expect(
        const OutputLengthMismatch(expected: 32, actual: 31).hashCode,
        const OutputLengthMismatch(expected: 32, actual: 31).hashCode,
      );
      expect(
        const OutputLengthMismatch(expected: 32, actual: 31) ==
            const OutputLengthMismatch(expected: 48, actual: 31),
        isFalse,
      );
      expect(
        const OutputLengthMismatch(expected: 32, actual: 31) ==
            const TranscriptHashLengthMismatch(expected: 32, actual: 31),
        isFalse,
      );
    });

    test('length gates run transcript before output', () {
      final prk = hkdfExtractFixed(
        'salt'.codeUnits,
        'ikm'.codeUnits,
        FixedHkdfHash.sha256,
      );
      // Both wrong: the transcript check wins.
      expect(
        () => deriveSecretFromTranscriptHashFixed(
          prk,
          utf8Bytes('derived'),
          Uint8List(31),
          Uint8List(31),
        ),
        throwsA(
          const TranscriptHashLengthMismatch(expected: 32, actual: 31),
        ),
      );
      prk.dispose();
    });

    test('expand gates run framing bound before framing', () {
      final prk = hkdfExtractFixed(
        'salt'.codeUnits,
        'ikm'.codeUnits,
        FixedHkdfHash.sha256,
      );
      // Oversized output with an empty label: the bound wins.
      expect(
        () => hkdfExpandLabelFixed(
          prk,
          Uint8List(0),
          Uint8List(0),
          Uint8List(0xffff + 1),
        ),
        throwsA(const OutputLengthTooLarge()),
      );
      // Empty output with an empty label: framing wins over the
      // HKDF empty-output rejection.
      expect(
        () => hkdfExpandLabelFixed(
          prk,
          Uint8List(0),
          Uint8List(0),
          Uint8List(0),
        ),
        throwsA(const FramingError(HkdfLabelError.emptyLabel)),
      );
      prk.dispose();
    });

    test('sha384 gates pin the 48 byte length', () {
      final prk = hkdfExtractFixed(
        'salt'.codeUnits,
        'ikm'.codeUnits,
        FixedHkdfHash.sha384,
      );
      expect(
        () => deriveSecretFromTranscriptHashFixed(
          prk,
          utf8Bytes('derived'),
          Uint8List(32),
          Uint8List(48),
        ),
        throwsA(
          const TranscriptHashLengthMismatch(expected: 48, actual: 32),
        ),
      );
      expect(
        () => deriveSecretFromTranscriptHashFixed(
          prk,
          utf8Bytes('derived'),
          Uint8List(48),
          Uint8List(32),
        ),
        throwsA(const OutputLengthMismatch(expected: 48, actual: 32)),
      );
      prk.dispose();
    });

    test('expansion failure rendering embeds hkdf text', () {
      expect(
        '${const ExpandError(HkdfOutputTooLong(requested: 8161, maximum: 8160))}',
        'TLS 1.3 HKDF expansion failed: HKDF output length 8161 exceeds '
            'maximum 8160 (255 * HashLen)',
      );
      expect(
        '${const DeriveExpandError(ExpandError(HkdfOutputTooShort()))}',
        'TLS 1.3 secret derivation failed: TLS 1.3 HKDF expansion failed: '
            'HKDF output length must be positive',
      );
    });
  });
}
