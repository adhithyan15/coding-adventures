/// Property tests for `coding_adventures_glyph_parser`, using
/// the in-lane `pbt` package: hostile bytes fail closed with
/// [GlyphError], outlines are well-formed, and decoding is
/// deterministic — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_font_parser/font_parser.dart' as font_parser;
import 'package:coding_adventures_glyph_parser/glyph_parser.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<List<int>> hostileBytes(int minLen, int maxLen) => Gen.list(
      minLen,
      maxLen,
      Gen.integer(BigInt.zero, BigInt.from(255)).map((i) => i.toInt()),
    );

GlyphParser? tryParser(List<int> bytes) {
  try {
    return GlyphParser.of(font_parser.load(bytes));
  } catch (_) {
    return null;
  }
}

void main() {
  group('properties', () {
    test('hostile bytes fail closed with GlyphError', () {
      check(
        'closed-vocabulary',
        checkProperty<List<int>>(
          BigInt.from(9901),
          PbtOptions(numTests: 300, seed: BigInt.from(9901)),
          (rng) => hostileBytes(0, 300).sample(rng),
          (input) {
            final parser = tryParser(input);
            if (parser == null) return true;
            for (var id = 0; id < parser.numGlyphs; id++) {
              try {
                parser.glyphOutline(id);
              } on GlyphError {
                // Expected refusal; keep probing the rest.
              }
            }
            return true;
          },
        ),
      );
    });

    test('outlines are well-formed commands', () {
      check(
        'outline-shape',
        checkProperty<List<int>>(
          BigInt.from(9902),
          PbtOptions(numTests: 300, seed: BigInt.from(9902)),
          (rng) => hostileBytes(0, 300).sample(rng),
          (input) {
            final parser = tryParser(input);
            if (parser == null) return true;
            for (var id = 0; id < parser.numGlyphs; id++) {
              GlyphOutline? outline;
              try {
                outline = parser.glyphOutline(id);
              } on GlyphError {
                continue;
              }
              if (outline == null) continue;
              if (outline.glyphId != id) return false;
              for (final contour in outline.contours) {
                if (contour.commands.isEmpty) return false;
                if (contour.commands.first is! MoveTo) return false;
                // Exactly one MoveTo, first.
                for (final cmd in contour.commands.skip(1)) {
                  if (cmd is MoveTo) return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      check(
        'determinism',
        checkProperty<List<int>>(
          BigInt.from(9903),
          PbtOptions(numTests: 200, seed: BigInt.from(9903)),
          (rng) => hostileBytes(0, 300).sample(rng),
          (input) {
            final parser = tryParser(input);
            if (parser == null) return true;
            for (var id = 0; id < parser.numGlyphs; id++) {
              GlyphOutline? first;
              try {
                first = parser.glyphOutline(id);
              } on GlyphError {
                continue;
              }
              if (parser.glyphOutline(id) != first) return false;
            }
            return true;
          },
        ),
      );
    });

    test('batch outlines match single outlines', () {
      check(
        'batch-consistent',
        checkProperty<List<int>>(
          BigInt.from(9904),
          PbtOptions(numTests: 200, seed: BigInt.from(9904)),
          (rng) => hostileBytes(0, 300).sample(rng),
          (input) {
            final parser = tryParser(input);
            if (parser == null) return true;
            final ids = [
              for (var id = 0; id < parser.numGlyphs; id++) id,
            ];
            final batch = parser.glyphOutlines(ids);
            if (batch.length != ids.length) return false;
            for (var i = 0; i < ids.length; i++) {
              final single = (() {
                try {
                  return GlyphOutlineOk(parser.glyphOutline(ids[i]));
                } on GlyphError catch (e) {
                  return GlyphOutlineErr(e);
                }
              })();
              final b = batch[i];
              if (single is GlyphOutlineOk && b is GlyphOutlineOk) {
                if (single.outline != b.outline) return false;
              } else if (single is GlyphOutlineErr && b is GlyphOutlineErr) {
                if (single.error != b.error) return false;
              } else {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('empty glyph data decodes to nothing', () {
      final empty = Uint8List(0);
      expect(tryParser(empty), isNull);
    });
  });
}
