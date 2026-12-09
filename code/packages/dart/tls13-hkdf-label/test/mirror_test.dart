/// Mirror tests for `coding_adventures_tls13_hkdf_label`:
/// every reference unit test transcribed. The JSON corpus
/// integration tests live in `corpus_test.dart`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:test/test.dart';

Uint8List unhex(String hex) => Uint8List.fromList([
      for (var i = 0; i < hex.length; i += 2)
        int.parse(hex.substring(i, i + 2), radix: 16)
    ]);

void main() {
  group('mirrors', () {
    test('encodes traffic key and iv labels exactly', () {
      final key = HkdfLabel(16, utf8Bytes('key'), Uint8List(0));
      final iv = HkdfLabel(12, utf8Bytes('iv'), Uint8List(0));
      final keyOutput = Uint8List(13);
      final ivOutput = Uint8List(12);

      expect(
        key.encode(keyOutput),
        Uint8List.fromList(
          [0x00, 0x10, 0x09, ...'tls13 key'.codeUnits, 0x00],
        ),
      );
      expect(
        iv.encode(ivOutput),
        Uint8List.fromList(
          [0x00, 0x0c, 0x08, ...'tls13 iv'.codeUnits, 0x00],
        ),
      );
    });

    test('retains public inputs and all uint16 output lengths', () {
      final context = Uint8List.fromList([0xaa, 0x55]);
      final zero = HkdfLabel(0, utf8Bytes('derived'), context);
      final maximum = HkdfLabel(0xffff, utf8Bytes('derived'), context);

      expect(zero.outputLength, 0);
      expect(maximum.outputLength, 0xffff);
      expect(zero.label, utf8Bytes('derived'));
      expect(zero.context, context);
    });

    test('accepts maximum label and context bounds', () {
      final label = Uint8List.fromList(List.filled(maxLabelLength, 0x6c));
      final context = Uint8List.fromList(List.filled(maxContextLength, 0x63));
      final framed = HkdfLabel(0xffff, label, context);
      final output = Uint8List(maxEncodedLength);
      final encoded = framed.encode(output);

      expect(framed.encodedLength, maxEncodedLength);
      expect(encoded.length, maxEncodedLength);
      expect(encoded.sublist(0, 3), Uint8List.fromList([0xff, 0xff, 0xff]));
      expect(encoded.sublist(3, 9), tls13LabelPrefix);
      expect(encoded[9 + maxLabelLength], 0xff);
      expect(encoded.sublist(10 + maxLabelLength), context);
    });

    test('rejects empty and oversized inputs', () {
      final longLabel = Uint8List.fromList(List.filled(maxLabelLength + 1, 0));
      final longContext =
          Uint8List.fromList(List.filled(maxContextLength + 1, 0));

      expect(
        () => HkdfLabel(16, Uint8List(0), Uint8List(0)),
        throwsA(HkdfLabelError.emptyLabel),
      );
      expect(
        () => HkdfLabel(16, longLabel, Uint8List(0)),
        throwsA(HkdfLabelError.labelTooLong),
      );
      expect(
        () => HkdfLabel(16, utf8Bytes('key'), longContext),
        throwsA(HkdfLabelError.contextTooLong),
      );
    });

    test('short output fails before mutation', () {
      final framed = HkdfLabel(16, utf8Bytes('key'), Uint8List(0));
      final output = Uint8List.fromList(List.filled(12, 0xa5));

      expect(
        () => framed.encode(output),
        throwsA(HkdfLabelError.outputTooSmall),
      );
      expect(output, Uint8List.fromList(List.filled(12, 0xa5)));
    });

    test('excess output is untouched after returned encoding', () {
      final framed = HkdfLabel(12, utf8Bytes('iv'), Uint8List(0));
      final output = Uint8List.fromList(List.filled(16, 0xa5));
      final encoded = framed.encode(output);
      expect(
        encoded,
        Uint8List.fromList(
          [0x00, 0x0c, 0x08, ...'tls13 iv'.codeUnits, 0x00],
        ),
      );

      expect(
        output.sublist(encoded.length),
        Uint8List.fromList(List.filled(4, 0xa5)),
      );
    });

    test('errors are stable and redacted', () {
      expect(
        '${HkdfLabelError.emptyLabel}',
        'TLS 1.3 HKDF label is empty',
      );
      expect(
        '${HkdfLabelError.labelTooLong}',
        'TLS 1.3 HKDF label exceeds its bound',
      );
      expect(
        '${HkdfLabelError.contextTooLong}',
        'TLS 1.3 HKDF context exceeds its bound',
      );
      expect(
        '${HkdfLabelError.outputTooSmall}',
        'TLS 1.3 HKDF label output is too small',
      );
    });

    test('expands rfc8448 sha256 derived secret', () {
      // RFC 8448 section 3 derives this value from the all-zero
      // early secret with the SHA-256 empty-string hash as context.
      final context = unhex(
        'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
      );
      final expected = unhex(
        '6f2615a108c702c5678f54fc9dbab69716c076189c48250cebeac3576c3611ba',
      );
      final prk = hkdfExtractFixed(
        [],
        List.filled(32, 0),
        FixedHkdfHash.sha256,
      );
      final output = Uint8List(32);

      hkdfExpandLabelFixed(prk, utf8Bytes('derived'), context, output);

      expect(output, expected);
      prk.dispose();
    });

    test('derives rfc8448 sha256 secret', () {
      // RFC 8448 section 3 derives this value from the all-zero
      // early secret with the SHA-256 empty-string transcript
      // hash as context.
      final transcriptHash = unhex(
        'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
      );
      final expected = unhex(
        '6f2615a108c702c5678f54fc9dbab69716c076189c48250cebeac3576c3611ba',
      );
      final prk = hkdfExtractFixed(
        [],
        List.filled(32, 0),
        FixedHkdfHash.sha256,
      );
      final output = Uint8List(32);

      deriveSecretFromTranscriptHashFixed(
        prk,
        utf8Bytes('derived'),
        transcriptHash,
        output,
      );

      expect(output, expected);
      prk.dispose();
    });

    test('derives independent sha384 secret', () {
      // Independently generated from RFC 8446 section 7.1 with
      // Python's standard-library SHA-384 and HMAC implementations.
      final transcriptHash = unhex(
        '37a8d6d4980e12984ba0607a9e84548acd518c5aa7c94890eae3854dd734ab2e'
        '80e8643cf6cb10ae7b467fa9fa3c9034',
      );
      final expected = unhex(
        '78e3bfd2b19036f0ea2ec81b0c35ca3c66bf04dd54dbcb2ae37d642f8ac723e6'
        '50e68bcdf6aa2a01fd0d43298efdaeb3',
      );
      final prk = hkdfExtractFixed(
        'derive-secret-salt'.codeUnits,
        'derive-secret-input'.codeUnits,
        FixedHkdfHash.sha384,
      );
      final output = Uint8List(48);

      deriveSecretFromTranscriptHashFixed(
        prk,
        utf8Bytes('c hs traffic'),
        transcriptHash,
        output,
      );

      expect(output, expected);
      prk.dispose();
    });

    test('derive secret public failures leave output unchanged', () {
      final prk = hkdfExtractFixed(
        'salt'.codeUnits,
        'ikm'.codeUnits,
        FixedHkdfHash.sha256,
      );
      final transcriptHash = Uint8List.fromList(List.filled(32, 0x42));
      final shortTranscriptHash = Uint8List.fromList(List.filled(31, 0x42));
      final oversizedLabel =
          Uint8List.fromList(List.filled(maxLabelLength + 1, 0x6c));
      final output = Uint8List.fromList(List.filled(32, 0xa5));
      final shortOutput = Uint8List.fromList(List.filled(31, 0xa5));

      expect(
        () => deriveSecretFromTranscriptHashFixed(
          prk,
          utf8Bytes('derived'),
          shortTranscriptHash,
          output,
        ),
        throwsA(
          const TranscriptHashLengthMismatch(expected: 32, actual: 31),
        ),
      );
      expect(output, Uint8List.fromList(List.filled(32, 0xa5)));

      expect(
        () => deriveSecretFromTranscriptHashFixed(
          prk,
          utf8Bytes('derived'),
          transcriptHash,
          shortOutput,
        ),
        throwsA(const OutputLengthMismatch(expected: 32, actual: 31)),
      );
      expect(shortOutput, Uint8List.fromList(List.filled(31, 0xa5)));

      expect(
        () => deriveSecretFromTranscriptHashFixed(
          prk,
          oversizedLabel,
          transcriptHash,
          output,
        ),
        throwsA(
          const DeriveExpandError(
            FramingError(HkdfLabelError.labelTooLong),
          ),
        ),
      );
      expect(output, Uint8List.fromList(List.filled(32, 0xa5)));
      prk.dispose();
    });

    test('derive secret errors are stable and payload free', () {
      expect(
        '${const TranscriptHashLengthMismatch(expected: 48, actual: 32)}',
        'TLS 1.3 transcript hash length 32 does not match '
            'selected hash length 48',
      );
      expect(
        '${const OutputLengthMismatch(expected: 32, actual: 31)}',
        'TLS 1.3 derived secret length 31 does not match '
            'selected hash length 32',
      );
      expect(
        '${const DeriveExpandError(FramingError(HkdfLabelError.emptyLabel))}',
        'TLS 1.3 secret derivation failed: TLS 1.3 HKDF framing failed: '
            'TLS 1.3 HKDF label is empty',
      );
    });

    test('expands sha384 across three hmac blocks', () {
      // Independently generated from RFC 8446 section 7.1 with
      // the Python standard library's SHA-384 HMAC implementation.
      final expected = unhex(
        '29e2f37a0cf31153c6b9760f5518eb5159d0db25f774e360927894d5bb9d3d5e'
        '83c4aa7756ecdd8db31c9b4dc79b128d1fa620f7748b7cc0eb984058e4619511'
        'f264c7b6d50638431e7d63b245058b5f819a32416ac84269e4a448c5ccc56c1f1f',
      );
      final prk = hkdfExtractFixed(
        'salt'.codeUnits,
        'ikm'.codeUnits,
        FixedHkdfHash.sha384,
      );
      final output = Uint8List(97);

      hkdfExpandLabelFixed(
        prk,
        utf8Bytes('key'),
        utf8Bytes('sha384 context'),
        output,
      );

      expect(output, expected);
      prk.dispose();
    });

    test('public failures leave output unchanged', () {
      final prk = hkdfExtractFixed(
        'salt'.codeUnits,
        'ikm'.codeUnits,
        FixedHkdfHash.sha256,
      );
      final output = Uint8List.fromList(List.filled(16, 0xa5));
      final oversizedLabel =
          Uint8List.fromList(List.filled(maxLabelLength + 1, 0x6c));
      final oversizedContext =
          Uint8List.fromList(List.filled(maxContextLength + 1, 0x63));

      expect(
        () => hkdfExpandLabelFixed(prk, Uint8List(0), Uint8List(0), output),
        throwsA(const FramingError(HkdfLabelError.emptyLabel)),
      );
      expect(output, Uint8List.fromList(List.filled(16, 0xa5)));
      expect(
        () => hkdfExpandLabelFixed(prk, oversizedLabel, Uint8List(0), output),
        throwsA(const FramingError(HkdfLabelError.labelTooLong)),
      );
      expect(output, Uint8List.fromList(List.filled(16, 0xa5)));
      expect(
        () => hkdfExpandLabelFixed(
          prk,
          utf8Bytes('key'),
          oversizedContext,
          output,
        ),
        throwsA(const FramingError(HkdfLabelError.contextTooLong)),
      );
      expect(output, Uint8List.fromList(List.filled(16, 0xa5)));
      prk.dispose();
    });

    test('hkdf length failures leave output unchanged', () {
      final prk = hkdfExtractFixed(
        'salt'.codeUnits,
        'ikm'.codeUnits,
        FixedHkdfHash.sha256,
      );
      final empty = Uint8List(0);
      expect(
        () => hkdfExpandLabelFixed(
          prk,
          utf8Bytes('key'),
          Uint8List(0),
          empty,
        ),
        throwsA(const ExpandError(HkdfOutputTooShort())),
      );

      final maximum = 255 * FixedHkdfHash.sha256.hashLen;
      final oversized = Uint8List.fromList(
        List.filled(maximum + 1, 0xa5),
      );
      expect(
        () => hkdfExpandLabelFixed(
          prk,
          utf8Bytes('key'),
          Uint8List(0),
          oversized,
        ),
        throwsA(
          ExpandError(
            HkdfOutputTooLong(requested: maximum + 1, maximum: maximum),
          ),
        ),
      );
      expect(oversized.every((byte) => byte == 0xa5), isTrue);

      final unrepresentable = Uint8List.fromList(
        List.filled(0xffff + 1, 0xa5),
      );
      expect(
        () => hkdfExpandLabelFixed(
          prk,
          utf8Bytes('key'),
          Uint8List(0),
          unrepresentable,
        ),
        throwsA(const OutputLengthTooLarge()),
      );
      expect(unrepresentable.every((byte) => byte == 0xa5), isTrue);
      prk.dispose();
    });

    test('composition errors are stable and redacted', () {
      expect(
        '${const OutputLengthTooLarge()}',
        'TLS 1.3 HKDF output exceeds its framing bound',
      );
      expect(
        '${const FramingError(HkdfLabelError.emptyLabel)}',
        'TLS 1.3 HKDF framing failed: TLS 1.3 HKDF label is empty',
      );
      expect(
        '${const ExpandError(HkdfOutputTooShort())}',
        'TLS 1.3 HKDF expansion failed: HKDF output length must be positive',
      );
    });
  });
}

Uint8List utf8Bytes(String text) => Uint8List.fromList(text.codeUnits);
