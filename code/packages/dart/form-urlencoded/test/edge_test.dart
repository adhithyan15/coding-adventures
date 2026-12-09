/// Edge tests for `coding_adventures_form_urlencoded`:
/// limit boundaries, error precedence, exact renderings,
/// borrow pinning, every encodable byte, and the
/// Dart-only lone-surrogate behavior.
library;

import 'dart:convert';

import 'dart:typed_data';

import 'package:coding_adventures_form_urlencoded/form_urlencoded.dart';
import 'package:test/test.dart';

bool _unescaped(int byte) =>
    byte >= 0x30 && byte <= 0x39 ||
    byte >= 0x41 && byte <= 0x5a ||
    byte >= 0x61 && byte <= 0x7a ||
    byte == 0x2a ||
    byte == 0x2d ||
    byte == 0x2e ||
    byte == 0x5f;

/// A scalar whose UTF-8 contains [byte], or null for the
/// thirteen byte values that never appear in valid UTF-8
/// (0xC0, 0xC1, 0xF5-0xFF).
int? _scalarContaining(int byte) {
  if (byte < 0x80) {
    return byte;
  }
  if (byte <= 0xbf) {
    return 0x80 + (byte - 0x80); // U+0080..U+00BF encode as C2 80..BF.
  }
  if (byte <= 0xdf) {
    if (byte < 0xc2) {
      return null;
    }
    return (byte & 0x1f) << 6;
  }
  if (byte <= 0xef) {
    if (byte == 0xe0) {
      return 0x0800;
    }
    if (byte == 0xed) {
      return 0xd7ff; // Dodge the surrogate range U+D800..U+DFFF.
    }
    return (byte & 0x0f) << 12;
  }
  if (byte == 0xf0) {
    return 0x10000;
  }
  if (byte <= 0xf3) {
    return (byte & 0x07) << 18;
  }
  if (byte == 0xf4) {
    return 0x100000;
  }
  return null;
}

void main() {
  group('edges', () {
    test('negative limits join the invalid channel', () {
      for (final make in [
        () => FormUrlEncodedLimits(-1, 0, 0),
        () => FormUrlEncodedLimits(0, -1, 0),
        () => FormUrlEncodedLimits(0, 0, -1),
        () => FormUrlEncodedLimits(-1, -1, -1),
      ]) {
        expect(make, throwsA(FormUrlEncodedError.invalidLimits));
      }
    });

    test('error renderings carry the exact Display text', () {
      expect('${FormUrlEncodedError.invalidLimits}',
          'invalid form-urlencoded limits');
      expect('${FormUrlEncodedError.tooManyFields}',
          'form-urlencoded field count exceeds its limit');
      expect('${FormUrlEncodedError.nameTooLong}',
          'form-urlencoded field name exceeds its byte limit');
      expect('${FormUrlEncodedError.valueTooLong}',
          'form-urlencoded field value exceeds its byte limit');
      expect('${FormUrlEncodedError.outputTooLong}',
          'form-urlencoded output exceeds its byte limit');
      expect('${FormUrlEncodedError.outputTooSmall}',
          'form-urlencoded output buffer is too small');
    });

    test('limits equality and rendering mirror the derived impls', () {
      final a = FormUrlEncodedLimits(16, 1024, 4096);
      final b = FormUrlEncodedLimits(16, 1024, 4096);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == 'not limits', isFalse);
      expect(a == FormUrlEncodedLimits(15, 1024, 4096), isFalse);
      expect(a == FormUrlEncodedLimits(16, 1023, 4096), isFalse);
      expect(a == FormUrlEncodedLimits(16, 1024, 4095), isFalse);
      expect(
        '$a',
        'FormUrlEncodedLimits { maximum_fields: 16, '
            'maximum_component_bytes: 1024, maximum_output_bytes: 4096 }',
      );
    });

    test('field and evidence renderings redact byte-exactly', () {
      const field = FormUrlEncodedField('b\u{fc}cher', 'x');
      expect(
        '$field',
        'FormUrlEncodedField { name: "[REDACTED]", name_length: 7, '
            'value: "[REDACTED]", value_length: 1 }',
      );
      final form = validateFormUrlencoded(
        [field, const FormUrlEncodedField('', '')],
        FormUrlEncodedLimits(16, 1024, 4096),
      );
      expect(
        '$form',
        'FormUrlEncoded { fields: "[REDACTED]", field_count: 2, '
            'encoded_length: ${form.encodedLength} }',
      );
      // 'bücher' encodes to 5 + 6 = 11 bytes, plus '=' and
      // 'x', plus '&', plus the empty field's '='.
      expect(form.encodedLength, 11 + 1 + 1 + 1 + 1);
    });

    test('field count boundary admits 64 and rejects 65', () {
      final wide = FormUrlEncodedLimits(64, 1024, 65536);
      final ok = [
        for (var i = 0; i < 64; i++) const FormUrlEncodedField('a', 'b')
      ];
      expect(validateFormUrlencoded(ok, wide).fields, hasLength(64));
      final tooMany = [...ok, const FormUrlEncodedField('a', 'b')];
      expect(
        () => validateFormUrlencoded(tooMany, wide),
        throwsA(FormUrlEncodedError.tooManyFields),
      );
    });

    test('component boundary admits 16384 bytes and rejects 16385', () {
      final limits = FormUrlEncodedLimits(
        64,
        maxFormUrlencodedComponentBytes,
        maxFormUrlencodedOutputBytes,
      );
      final edge = 'x' * 16384;
      expect(
        validateFormUrlencoded(
          [FormUrlEncodedField(edge, edge)],
          limits,
        ).encodedLength,
        16384 + 1 + 16384,
      );
      final over = '${edge}x';
      expect(
        () => validateFormUrlencoded([FormUrlEncodedField(over, '')], limits),
        throwsA(FormUrlEncodedError.nameTooLong),
      );
      expect(
        () => validateFormUrlencoded([FormUrlEncodedField('', over)], limits),
        throwsA(FormUrlEncodedError.valueTooLong),
      );
    });

    test('output boundary admits the ceiling and rejects one more', () {
      // ('xxx', 'yy') encodes to 3 + 1 + 2 = 6 bytes.
      const field = FormUrlEncodedField('xxx', 'yy');
      final exact = FormUrlEncodedLimits(1, 1024, 6);
      expect(
        validateFormUrlencoded([field], exact).encodedLength,
        6,
      );
      final tight = FormUrlEncodedLimits(1, 1024, 5);
      expect(
        () => validateFormUrlencoded([field], tight),
        throwsA(FormUrlEncodedError.outputTooLong),
      );
    });

    test('error precedence is count then name then value then output', () {
      final limits = FormUrlEncodedLimits(1, 4, 4);
      final long = 'x' * 1025;
      // Count beats everything, even with bad components.
      expect(
        () => validateFormUrlencoded(
          [FormUrlEncodedField(long, long), FormUrlEncodedField(long, long)],
          limits,
        ),
        throwsA(FormUrlEncodedError.tooManyFields),
      );
      // Name beats value and output.
      expect(
        () => validateFormUrlencoded(
          [FormUrlEncodedField(long, long)],
          limits,
        ),
        throwsA(FormUrlEncodedError.nameTooLong),
      );
      // Value beats output.
      expect(
        () => validateFormUrlencoded(
          [const FormUrlEncodedField('ok', 'way-too-long')],
          limits,
        ),
        throwsA(FormUrlEncodedError.valueTooLong),
      );
      // The second field is checked too.
      final twoFields = FormUrlEncodedLimits(2, 4, 32);
      expect(
        () => validateFormUrlencoded(
          [
            const FormUrlEncodedField('a', 'b'),
            const FormUrlEncodedField('toolongname', 'b'),
          ],
          twoFields,
        ),
        throwsA(FormUrlEncodedError.nameTooLong),
      );
    });

    test('zero limits admit only the empty form', () {
      final zero = FormUrlEncodedLimits(0, 0, 0);
      expect(validateFormUrlencoded([], zero).encodedLength, 0);
      expect(
        () => validateFormUrlencoded(
          [const FormUrlEncodedField('', '')],
          zero,
        ),
        throwsA(FormUrlEncodedError.tooManyFields),
      );
      final noOutput = FormUrlEncodedLimits(1, 0, 0);
      expect(
        () => validateFormUrlencoded(
          [const FormUrlEncodedField('', '')],
          noOutput,
        ),
        throwsA(FormUrlEncodedError.outputTooLong),
      );
    });

    test('exact-size output buffer encodes; one short stays unchanged', () {
      final form = validateFormUrlencoded(
        [const FormUrlEncodedField('a', 'b c')],
        FormUrlEncodedLimits(16, 1024, 4096),
      );
      expect(form.encodedLength, 5);
      final exact = Uint8List(5);
      expect(
        encodeFormUrlencoded(form, exact),
        Uint8List.fromList('a=b+c'.codeUnits),
      );
      final short = Uint8List.fromList(List.filled(4, 0xa5));
      expect(
        () => encodeFormUrlencoded(form, short),
        throwsA(FormUrlEncodedError.outputTooSmall),
      );
      expect(short, Uint8List.fromList(List.filled(4, 0xa5)));
    });

    test('validated fields are pinned against caller mutation', () {
      final fields = [
        const FormUrlEncodedField('a', 'b'),
        const FormUrlEncodedField('c', 'd'),
      ];
      final form = validateFormUrlencoded(
        fields,
        FormUrlEncodedLimits(16, 1024, 4096),
      );
      fields.clear();
      fields.add(const FormUrlEncodedField('zzz', 'zzz'));
      expect(form.fields, hasLength(2));
      expect(form.fields[0].name, 'a');
      expect(() => form.fields.add(fields[0]), throwsUnsupportedError);
    });

    test('returned prefix view aliases the output buffer', () {
      final form = validateFormUrlencoded(
        [const FormUrlEncodedField('a', 'b')],
        FormUrlEncodedLimits(16, 1024, 4096),
      );
      final output = Uint8List.fromList([0, 0, 0, 0xa5]);
      final prefix = encodeFormUrlencoded(form, output);
      expect(prefix, Uint8List.fromList('a=b'.codeUnits));
      expect(prefix.length, 3);
      // The view is the reference `&mut output[..len]`: writes
      // through either handle are visible through the other.
      prefix[0] = 0x7a; // 'z'
      expect(output[0], 0x7a);
      output[1] = 0x79; // 'y'
      expect(prefix[1], 0x79);
      expect(output[3], 0xa5);
    });

    test('every byte value encodable from a string encodes by shape', () {
      final limits = FormUrlEncodedLimits(16, 1024, 4096);
      var covered = 0;
      for (var byte = 0; byte < 256; byte++) {
        final scalar = _scalarContaining(byte);
        if (scalar == null) {
          continue;
        }
        covered++;
        final text = String.fromCharCode(scalar);
        expect(utf8.encode(text).contains(byte), isTrue);
        final form = validateFormUrlencoded(
          [FormUrlEncodedField(text, text)],
          limits,
        );
        final output = Uint8List.fromList(List.filled(form.encodedLength, 0));
        final encoded = encodeFormUrlencoded(form, output);
        final expected = byte == 0x20
            ? '+'
            : _unescaped(byte)
                ? String.fromCharCode(byte)
                : '%${byte.toRadixString(16).toUpperCase().padLeft(2, '0')}';
        final rendered = String.fromCharCodes(encoded);
        // The component appears exactly twice (name and value);
        // every '%' starts a genuine triple, so triple counts
        // are exact, and single-char renderings never collide
        // with the raw '=' separator.
        expect(rendered.split(expected).length - 1, 2);
      }
      // All but the thirteen byte values absent from valid UTF-8.
      expect(covered, 256 - 13);
    });

    test('lone surrogates follow Dart utf8 substitution', () {
      // Dart-only domain: the reference `&str` inputs cannot
      // hold a lone surrogate, while Dart strings can.
      // `utf8.encode` substitutes U+FFFD (EF BF BD).
      const field = FormUrlEncodedField('\ud800', 'x');
      expect(
        '$field',
        'FormUrlEncodedField { name: "[REDACTED]", name_length: 3, '
            'value: "[REDACTED]", value_length: 1 }',
      );
      final form = validateFormUrlencoded(
        [field],
        FormUrlEncodedLimits(16, 1024, 4096),
      );
      expect(form.encodedLength, 9 + 1 + 1);
      final output = Uint8List(form.encodedLength);
      expect(
        encodeFormUrlencoded(form, output),
        Uint8List.fromList('%EF%BF%BD=x'.codeUnits),
      );
    });
  });
}
