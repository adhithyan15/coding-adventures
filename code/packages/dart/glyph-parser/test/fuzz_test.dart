/// Hostile-input fuzz campaign for
/// `coding_adventures_glyph_parser`, using the in-lane `fuzz`
/// package: raw bytes drive font loading plus outline decoding for
/// every glyph id. Only font-loader failures and [GlyphError] may
/// escape; every successful decode must be well-formed and
/// deterministic. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_font_parser/font_parser.dart' as font_parser;
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_glyph_parser/glyph_parser.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  late final font_parser.FontFile font;
  try {
    font = font_parser.load(input);
  } catch (_) {
    cov.recordEdge(100);
    return const OutcomePass();
  }
  late final GlyphParser parser;
  try {
    parser = GlyphParser.of(font);
  } on GlyphError {
    cov.recordEdge(101);
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  cov.recordEdge(102);
  for (var id = 0; id < parser.numGlyphs; id++) {
    GlyphOutline? outline;
    try {
      outline = parser.glyphOutline(id);
    } on GlyphError {
      continue;
    } catch (e) {
      return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
    }
    if (outline == null) continue;
    cov.recordEdge(200 + (outline.contours.length % 16));
    if (outline.glyphId != id) {
      return const OutcomeCrash('model-divergence', ['glyph-id']);
    }
    for (final contour in outline.contours) {
      if (contour.commands.isEmpty || contour.commands.first is! MoveTo) {
        return const OutcomeCrash('model-divergence', ['contour-shape']);
      }
    }
    GlyphOutline? again;
    try {
      again = parser.glyphOutline(id);
    } catch (e) {
      return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
    }
    if (again != outline) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      // A plausible sfnt header with no tables.
      Uint8List.fromList(
          [0x00, 0x01, 0x00, 0x00, 0x00, 0x07, 0, 0, 0, 0, 0, 0]),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(9910)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  }, timeout: const Timeout(Duration(minutes: 10)));
}
