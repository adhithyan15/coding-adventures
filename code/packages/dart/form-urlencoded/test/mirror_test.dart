/// Mirror tests for `coding_adventures_form_urlencoded`:
/// every reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_form_urlencoded/form_urlencoded.dart';
import 'package:test/test.dart';

FormUrlEncodedLimits limits() => FormUrlEncodedLimits(16, 1024, 4096);

void main() {
  group('mirrors', () {
    test('encodes oauth shaped fields with exact form profile', () {
      final fields = [
        const FormUrlEncodedField('grant_type', 'authorization_code'),
        const FormUrlEncodedField('code', 'a b/c~'),
      ];
      final form = validateFormUrlencoded(fields, limits());
      final output = Uint8List.fromList(List.filled(4096, 0xa5));
      final encoded = encodeFormUrlencoded(form, output);
      final encodedLength = encoded.length;

      expect(
        encoded,
        Uint8List.fromList(
          'grant_type=authorization_code&code=a+b%2Fc%7E'.codeUnits,
        ),
      );
      expect(form.encodedLength, encodedLength);
      expect(output[encodedLength], 0xa5);
    });

    test('preserves order duplicates and empty components', () {
      final fields = [
        const FormUrlEncodedField('', ''),
        const FormUrlEncodedField('scope', 'one'),
        const FormUrlEncodedField('scope', 'two'),
      ];
      final form = validateFormUrlencoded(fields, limits());
      final output = Uint8List(64);
      expect(
        encodeFormUrlencoded(form, output),
        Uint8List.fromList('=&scope=one&scope=two'.codeUnits),
      );
      expect(form.fields[1].name, 'scope');
      expect(form.fields[2].value, 'two');
    });

    test('encodes utf8 bytes reserved bytes and safe ascii', () {
      final fields = [
        const FormUrlEncodedField('safe', 'AZaz09*-._'),
        const FormUrlEncodedField('utf8', 'b\u{fc}cher'),
        const FormUrlEncodedField('reserved', '+&=%'),
      ];
      final form = validateFormUrlencoded(fields, limits());
      final output = Uint8List(128);
      expect(
        encodeFormUrlencoded(form, output),
        Uint8List.fromList(
          'safe=AZaz09*-._&utf8=b%C3%BCcher&reserved=%2B%26%3D%25'.codeUnits,
        ),
      );
    });

    test('empty field sequence encodes as empty output', () {
      final form = validateFormUrlencoded([], limits());
      final output = Uint8List(0);
      expect(encodeFormUrlencoded(form, output), Uint8List(0));
    });

    test('validates zero and exact package limit ceilings', () {
      final zero = FormUrlEncodedLimits(0, 0, 0);
      expect(validateFormUrlencoded([], zero).encodedLength, 0);

      final maximum = FormUrlEncodedLimits(
        maxFormUrlencodedFields,
        maxFormUrlencodedComponentBytes,
        maxFormUrlencodedOutputBytes,
      );
      expect(maximum.maximumFields, maxFormUrlencodedFields);
      expect(
        maximum.maximumComponentBytes,
        maxFormUrlencodedComponentBytes,
      );
      expect(maximum.maximumOutputBytes, maxFormUrlencodedOutputBytes);

      for (final invalid in [
        () => FormUrlEncodedLimits(maxFormUrlencodedFields + 1, 0, 0),
        () => FormUrlEncodedLimits(
              0,
              maxFormUrlencodedComponentBytes + 1,
              0,
            ),
        () => FormUrlEncodedLimits(
              0,
              0,
              maxFormUrlencodedOutputBytes + 1,
            ),
      ]) {
        expect(
          invalid,
          throwsA(FormUrlEncodedError.invalidLimits),
        );
      }
    });

    test('rejects field component and encoded output limit violations', () {
      final two = [
        const FormUrlEncodedField('a', 'b'),
        const FormUrlEncodedField('c', 'd'),
      ];
      final oneField = FormUrlEncodedLimits(1, 1024, 4096);
      expect(
        () => validateFormUrlencoded(two, oneField),
        throwsA(FormUrlEncodedError.tooManyFields),
      );

      final long = 'x' * 1025;
      final name = [FormUrlEncodedField(long, '')];
      expect(
        () => validateFormUrlencoded(name, limits()),
        throwsA(FormUrlEncodedError.nameTooLong),
      );
      final value = [FormUrlEncodedField('', long)];
      expect(
        () => validateFormUrlencoded(value, limits()),
        throwsA(FormUrlEncodedError.valueTooLong),
      );

      final escaped = [const FormUrlEncodedField('x', '////')];
      final tightOutput = FormUrlEncodedLimits(1, 1024, 8);
      expect(
        () => validateFormUrlencoded(escaped, tightOutput),
        throwsA(FormUrlEncodedError.outputTooLong),
      );
    });

    test('leaves undersized output unchanged', () {
      final fields = [const FormUrlEncodedField('secret', 'value')];
      final form = validateFormUrlencoded(fields, limits());
      final output = Uint8List.fromList(List.filled(8, 0xa5));
      expect(
        () => encodeFormUrlencoded(form, output),
        throwsA(FormUrlEncodedError.outputTooSmall),
      );
      expect(output, Uint8List.fromList(List.filled(8, 0xa5)));
    });

    test('debug and errors do not render sensitive fields', () {
      final fields = [
        const FormUrlEncodedField('refresh_token', 'secret-value'),
      ];
      final form = validateFormUrlencoded(fields, limits());
      for (final debug in ['${fields[0]}', '$form']) {
        expect(debug.contains('refresh_token'), isFalse);
        expect(debug.contains('secret-value'), isFalse);
        expect(debug.contains('[REDACTED]'), isTrue);
      }

      final tight = FormUrlEncodedLimits(1, 4, 32);
      try {
        validateFormUrlencoded(fields, tight);
        fail('expected nameTooLong');
      } on FormUrlEncodedError catch (error) {
        expect(error.toString().contains('refresh_token'), isFalse);
      }
    });
  });
}
