/// Fuzz campaign for `coding_adventures_form_urlencoded`,
/// using the in-lane `fuzz` package: hostile bytes choose
/// fields and limits, and the model asserts validation only
/// ever throws [FormUrlEncodedError], stays deterministic,
/// keeps accepted verdicts consistent, and leaves short
/// buffers unchanged. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_form_urlencoded/form_urlencoded.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  String text(int maxChars) {
    final chars = <int>[];
    final count = b() % (maxChars + 1);
    for (var i = 0; i < count; i++) {
      final pick = b();
      if (pick < 128) {
        chars.add(pick); // ASCII-heavy, NUL included.
      } else if (pick < 192) {
        chars.add(0xe000 + pick); // BMP, surrogate-free.
      } else if (pick < 224) {
        chars.add(0x10000 + (pick - 192) * 257); // Astral.
      } else {
        // Lone surrogates exercise the substitution path.
        chars.add(0xd800 + (pick - 224) % 0x400);
      }
    }
    return String.fromCharCodes(chars);
  }

  try {
    final fieldCount = b() % 70;
    final fields = [
      for (var i = 0; i < fieldCount; i++)
        FormUrlEncodedField(text(14), text(14))
    ];
    cov.recordEdge(32 + (fieldCount % 32));
    final limits = FormUrlEncodedLimits(
      b() % 70,
      (b() * 256 + b()) % 17001,
      (b() * 256 + b()) % 66001,
    );
    cov.recordEdge(64 + (limits.maximumFields % 16));

    String run() {
      try {
        final form = validateFormUrlencoded(fields, limits);
        return 'ok:${form.encodedLength}';
      } on FormUrlEncodedError catch (e) {
        return 'err:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    if (!a.startsWith('ok:')) {
      return const OutcomePass();
    }
    final form = validateFormUrlencoded(fields, limits);
    cov.recordEdge(80 + (form.encodedLength % 16));

    final output = Uint8List.fromList(
      List.filled(form.encodedLength, 0xa5),
    );
    final encoded = encodeFormUrlencoded(form, output);
    if (encoded.length != form.encodedLength) {
      return OutcomeCrash('prefix-length-drift', ['model']);
    }
    // Short buffers throw and stay unchanged.
    if (form.encodedLength > 0) {
      final short = Uint8List.fromList(
        List.filled(form.encodedLength - 1, 0xa5),
      );
      try {
        encodeFormUrlencoded(form, short);
        return OutcomeCrash('short-buffer-accepted', ['model']);
      } on FormUrlEncodedError catch (e) {
        if (e != FormUrlEncodedError.outputTooSmall) {
          return OutcomeCrash('short-buffer-wrong-error', ['model']);
        }
      }
      if (short.any((byte) => byte != 0xa5)) {
        return OutcomeCrash('short-buffer-mutated', ['model']);
      }
    }
    // Field renderings only depend on byte lengths; the
    // evidence rendering adds the encoded length, so its mask
    // preserves per-byte widths ('q' unescaped, ' ' space,
    // '%' escaped).
    bool unescaped(int byte) =>
        byte >= 0x30 && byte <= 0x39 ||
        byte >= 0x41 && byte <= 0x5a ||
        byte >= 0x61 && byte <= 0x7a ||
        byte == 0x2a ||
        byte == 0x2d ||
        byte == 0x2e ||
        byte == 0x5f;
    String widthMask(String component) =>
        String.fromCharCodes(utf8.encode(component).map(
              (byte) => unescaped(byte)
                  ? 0x71
                  : byte == 0x20
                      ? 0x20
                      : 0x25,
            ));
    final masked = [
      for (final field in fields)
        FormUrlEncodedField(
          widthMask(field.name),
          widthMask(field.value),
        )
    ];
    for (var i = 0; i < fields.length; i++) {
      final lengthMasked = FormUrlEncodedField(
        'q' * utf8.encode(fields[i].name).length,
        'q' * utf8.encode(fields[i].value).length,
      );
      if ('$lengthMasked' != '${fields[i]}') {
        return OutcomeCrash('field-rendering-payload-leak', ['redaction']);
      }
    }
    final maskedForm = validateFormUrlencoded(masked, limits);
    if ('$maskedForm' != '$form') {
      return OutcomeCrash('evidence-rendering-payload-leak', ['redaction']);
    }
    return const OutcomePass();
  } on FormUrlEncodedError {
    // Limits construction only throws the lane error.
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([2, 3, 97, 98, 1, 120, 16, 4, 0, 16, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList([70, 70, 70, 32, 32, 37, 61, 38]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1296); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1296)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
