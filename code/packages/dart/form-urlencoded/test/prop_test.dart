/// Property tests for `coding_adventures_form_urlencoded`,
/// using the in-lane `pbt` package: the length model, the
/// encode model, ceiling tightening, and redaction — all with
/// fixed seeds.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_form_urlencoded/form_urlencoded.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

// The model spells the unescaped set as a table (the
// implementation spells it as comparisons), so a shared
// transcription slip cannot hide in both.
final Set<int> _unescapedSet = {
  for (var c = 0x30; c <= 0x39; c++) c,
  for (var c = 0x41; c <= 0x5a; c++) c,
  for (var c = 0x61; c <= 0x7a; c++) c,
  0x2a,
  0x2d,
  0x2e,
  0x5f,
};

int _modelWidth(int byte) =>
    _unescapedSet.contains(byte) || byte == 0x20 ? 1 : 3;

String _modelRender(int byte) {
  if (_unescapedSet.contains(byte)) {
    return String.fromCharCode(byte);
  }
  if (byte == 0x20) {
    return '+';
  }
  return '%${byte.toRadixString(16).toUpperCase().padLeft(2, '0')}';
}

int _modelLength(List<FormUrlEncodedField> fields) {
  var length = 0;
  for (var i = 0; i < fields.length; i++) {
    if (i != 0) {
      length += 1;
    }
    for (final byte in utf8.encode(fields[i].name)) {
      length += _modelWidth(byte);
    }
    length += 1; // '='
    for (final byte in utf8.encode(fields[i].value)) {
      length += _modelWidth(byte);
    }
  }
  return length;
}

String _modelEncode(List<FormUrlEncodedField> fields) {
  final out = StringBuffer();
  for (var i = 0; i < fields.length; i++) {
    if (i != 0) {
      out.write('&');
    }
    for (final byte in utf8.encode(fields[i].name)) {
      out.write(_modelRender(byte));
    }
    out.write('=');
    for (final byte in utf8.encode(fields[i].value)) {
      out.write(_modelRender(byte));
    }
  }
  return out.toString();
}

Gen<String> _textGen() {
  final ascii = Gen.integer(_b(0), _b(0x7f));
  final bmp = Gen.integer(_b(0), _b(0xd7ff));
  final astral = Gen.integer(_b(0xe000), _b(0x10ffff));
  final scalar = Gen.oneOf([ascii, ascii, bmp, astral]);
  return Gen((rng) => String.fromCharCodes(
      Gen.list(0, 12, scalar).sample(rng).map((c) => c.toInt())));
}

Gen<FormUrlEncodedField> _fieldGen() => Gen((rng) {
      final pair = Gen.tuple2(_textGen(), _textGen()).sample(rng);
      return FormUrlEncodedField(pair.$1, pair.$2);
    });

void main() {
  group('properties', () {
    test('encoded length matches the width model', () {
      final gen = Gen.list(0, 8, _fieldGen());
      _check(
        'length model',
        checkProperty<List<FormUrlEncodedField>>(
          _b(12901),
          PbtOptions(numTests: 400, seed: _b(12901)),
          (rng) => gen.sample(rng),
          (fields) {
            final limits = FormUrlEncodedLimits(64, 16384, 65536);
            final form = validateFormUrlencoded(fields, limits);
            return form.encodedLength == _modelLength(fields);
          },
        ),
      );
    });

    test('encoded bytes match the render model', () {
      final gen = Gen.list(0, 8, _fieldGen());
      _check(
        'render model',
        checkProperty<List<FormUrlEncodedField>>(
          _b(12902),
          PbtOptions(numTests: 400, seed: _b(12902)),
          (rng) => gen.sample(rng),
          (fields) {
            final limits = FormUrlEncodedLimits(64, 16384, 65536);
            final form = validateFormUrlencoded(fields, limits);
            final output = Uint8List(form.encodedLength);
            final encoded = encodeFormUrlencoded(form, output);
            final expected = _modelEncode(fields);
            if (encoded.length != expected.length) {
              return false;
            }
            for (var i = 0; i < expected.length; i++) {
              if (encoded[i] != expected.codeUnitAt(i)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('tightening the output ceiling flips the verdict', () {
      final gen = Gen.list(1, 6, _fieldGen());
      _check(
        'tightening',
        checkProperty<List<FormUrlEncodedField>>(
          _b(12903),
          PbtOptions(numTests: 400, seed: _b(12903)),
          (rng) => gen.sample(rng),
          (fields) {
            final wide = FormUrlEncodedLimits(64, 16384, 65536);
            final form = validateFormUrlencoded(fields, wide);
            final exact = FormUrlEncodedLimits(64, 16384, form.encodedLength);
            if (validateFormUrlencoded(fields, exact).encodedLength !=
                form.encodedLength) {
              return false;
            }
            if (form.encodedLength == 0) {
              return true;
            }
            final tight =
                FormUrlEncodedLimits(64, 16384, form.encodedLength - 1);
            try {
              validateFormUrlencoded(fields, tight);
              return false;
            } on FormUrlEncodedError catch (error) {
              return error == FormUrlEncodedError.outputTooLong;
            }
          },
        ),
      );
    });

    test('renderings depend only on lengths and widths, never payloads', () {
      final gen = Gen.list(0, 6, _fieldGen());
      _check(
        'redaction',
        checkProperty<List<FormUrlEncodedField>>(
          _b(12904),
          PbtOptions(numTests: 400, seed: _b(12904)),
          (rng) => gen.sample(rng),
          (fields) {
            // Field renderings only depend on byte lengths.
            String mask(String component) =>
                'q' * utf8.encode(component).length;
            final masked = [
              for (final field in fields)
                FormUrlEncodedField(mask(field.name), mask(field.value))
            ];
            for (var i = 0; i < fields.length; i++) {
              if ('${fields[i]}' != '${masked[i]}') {
                return false;
              }
            }
            // Evidence renderings add the encoded length, which
            // depends on per-byte widths — so the evidence mask
            // preserves widths instead ('q' unescaped, ' '
            // space, '%' escaped).
            String widthMask(String component) =>
                String.fromCharCodes(utf8.encode(component).map(
                      (byte) => _unescapedSet.contains(byte)
                          ? 0x71
                          : byte == 0x20
                              ? 0x20
                              : 0x25,
                    ));
            final widthMasked = [
              for (final field in fields)
                FormUrlEncodedField(
                  widthMask(field.name),
                  widthMask(field.value),
                )
            ];
            final limits = FormUrlEncodedLimits(64, 16384, 65536);
            final form = validateFormUrlencoded(fields, limits);
            final widthMaskedForm = validateFormUrlencoded(widthMasked, limits);
            return '$form' == '$widthMaskedForm';
          },
        ),
      );
    });
  });
}
