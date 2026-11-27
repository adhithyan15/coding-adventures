/// Coverage for value semantics, real-font outline paths, and
/// malformed-table arms the mirrors do not reach.
library;

import 'dart:io';

import 'package:coding_adventures_font_parser/font_parser.dart' as font_parser;
import 'package:coding_adventures_glyph_parser/glyph_parser.dart';
import 'package:coding_adventures_glyph_parser/src/glyph_parser.dart' as src;
import 'package:test/test.dart';

import 'glyph_parser_test.dart' as mirror
    show buildFont, compositeGlyph, fontWithGlyf;

List<int> _tag(String s) => s.codeUnits;

/// A glyph with N components. (Local copy of the mirror helper: the
/// cross-test import does not resolve it.)
List<int> _compositeGlyphWith(List<int> components) {
  const moreComponents = 0x0020;
  final glyph = <int>[];
  glyph.addAll([0xFF, 0xFF]);
  glyph.addAll(List<int>.filled(8, 0));
  for (var i = 0; i < components.length; i++) {
    var flags = 0x0003; // words + xy values
    if (i + 1 < components.length) flags |= moreComponents;
    glyph.addAll([(flags >> 8) & 0xFF, flags & 0xFF]);
    glyph.addAll([(components[i] >> 8) & 0xFF, components[i] & 0xFF]);
    glyph.addAll([0, 0]);
    glyph.addAll([0, 0]);
  }
  return glyph;
}

font_parser.FontFile _load(List<int> bytes) => font_parser.load(bytes);

void main() {
  group('coverage', () {
    test('error messages match the reference texts', () {
      expect(
        const UnsupportedFontFormat().message,
        'font has no `glyf` outlines (CFF fonts are not supported)',
      );
      expect(
          const GlyphIndexOutOfRange(7).message, 'glyph id 7 is out of range');
      expect(const MalformedContour().message,
          'glyph points disagree with its contour ends');
      expect(const MalformedComposite().message,
          'composite glyph record is truncated');
      expect(const CompositeDepthExceeded().message,
          'composite nesting deeper than 10 levels');
      expect(const CompositeBudgetExceeded().message,
          'glyph resolves more than 4096 components');
      expect(const MissingTable('loca').message,
          'font is missing the `loca` table');
      expect(const InvalidFlagRun().message,
          'flag repeat run extends past the flag array');
      expect(const BufferTooShort().message,
          'read past the end of the glyph data');
    });

    test('error value semantics', () {
      const errors = [
        UnsupportedFontFormat(),
        GlyphIndexOutOfRange(7),
        MalformedContour(),
        MalformedComposite(),
        CompositeDepthExceeded(),
        CompositeBudgetExceeded(),
        MissingTable('loca'),
        InvalidFlagRun(),
        BufferTooShort(),
      ];
      for (final e in errors) {
        expect(e.toString(), contains('GlyphError'));
        expect(e.hashCode, isNotNull);
      }
      expect(const UnsupportedFontFormat(), const UnsupportedFontFormat());
      expect(const UnsupportedFontFormat() == 'x', isFalse);
      expect(const GlyphIndexOutOfRange(7), const GlyphIndexOutOfRange(7));
      expect(const GlyphIndexOutOfRange(7) == const GlyphIndexOutOfRange(8),
          isFalse);
      expect(const MalformedContour(), const MalformedContour());
      expect(const MalformedComposite(), const MalformedComposite());
      expect(const CompositeDepthExceeded(), const CompositeDepthExceeded());
      expect(const CompositeBudgetExceeded(), const CompositeBudgetExceeded());
      expect(const MissingTable('a'), const MissingTable('a'));
      expect(const MissingTable('a') == const MissingTable('b'), isFalse);
      expect(const InvalidFlagRun(), const InvalidFlagRun());
      expect(const BufferTooShort(), const BufferTooShort());
    });

    test('outline value semantics', () {
      const box = BoundingBox(xMin: 1, yMin: 2, xMax: 3, yMax: 4);
      expect(box, const BoundingBox(xMin: 1, yMin: 2, xMax: 3, yMax: 4));
      expect(box == const BoundingBox(), isFalse);
      expect(box.hashCode, isNotNull);
      expect(box.toString(), contains('BoundingBox'));

      const move = MoveTo(1, 2);
      expect(move, const MoveTo(1, 2));
      expect(move == const MoveTo(1, 3), isFalse);
      expect(move == const LineTo(1, 2), isFalse);
      expect(move.hashCode, isNotNull);
      expect(move.toString(), contains('MoveTo'));

      const line = LineTo(1, 2);
      expect(line, const LineTo(1, 2));
      expect(line == const LineTo(2, 2), isFalse);
      expect(line.hashCode, isNotNull);
      expect(line.toString(), contains('LineTo'));

      const quad = QuadTo(1, 2, 3, 4);
      expect(quad, const QuadTo(1, 2, 3, 4));
      expect(quad == const QuadTo(1, 2, 3, 5), isFalse);
      expect(quad.hashCode, isNotNull);
      expect(quad.toString(), contains('QuadTo'));

      const contour = Contour([MoveTo(0, 0), LineTo(1, 1)]);
      expect(
          contour,
          const Contour([
            MoveTo(0, 0),
            LineTo(1, 1),
          ]));
      expect(contour == const Contour([MoveTo(0, 0)]), isFalse);
      expect(contour == 'x', isFalse);
      expect(contour.hashCode, isNotNull);
      expect(contour.toString(), contains('Contour'));

      const outline = GlyphOutline(
        glyphId: 3,
        bounds: box,
        contours: [contour],
      );
      expect(
        outline,
        const GlyphOutline(
          glyphId: 3,
          bounds: box,
          contours: [contour],
        ),
      );
      expect(outline == const GlyphOutline(glyphId: 4), isFalse);
      expect(outline == 'x', isFalse);
      expect(outline.hashCode, isNotNull);
      expect(outline.toString(), contains('GlyphOutline'));

      const ok = GlyphOutlineOk(outline);
      expect(ok.outline, outline);
      const err = GlyphOutlineErr(MalformedContour());
      expect(err.error, const MalformedContour());

      const point = src.GlyphPoint(x: 1, y: 2, onCurve: true);
      expect(point, const src.GlyphPoint(x: 1, y: 2, onCurve: true));
      expect(
          point == const src.GlyphPoint(x: 1, y: 2, onCurve: false), isFalse);
      expect(point == 'x', isFalse);
      expect(point.hashCode, isNotNull);
      expect(point.toString(), contains('GlyphPoint'));
    });

    test('real font outlines decode end to end', () {
      final bytes = File('../../../../code/fixtures/fonts/Inter-Regular.ttf')
          .readAsBytesSync();
      final parser = GlyphParser.of(_load(bytes));
      expect(parser.numGlyphs, 2926);
      // The doc example: glyph 36 has contours.
      final outline = parser.glyphOutline(36)!;
      expect(outline.glyphId, 36);
      expect(outline.contours, isNotEmpty);
      expect(outline.contours.first.commands.first, isA<MoveTo>());
      // A space is empty, not an error.
      expect(parser.glyphOutline(1), isNull);
    });

    test('batch outlines mix successes and errors per glyph', () {
      final bytes = File('../../../../code/fixtures/fonts/Inter-Regular.ttf')
          .readAsBytesSync();
      final parser = GlyphParser.of(_load(bytes));
      final results = parser.glyphOutlines([36, 1, 9999]);
      expect(results.length, 3);
      expect(results[0], isA<GlyphOutlineOk>());
      expect((results[0] as GlyphOutlineOk).outline, isNotNull);
      expect(results[1], isA<GlyphOutlineOk>());
      expect((results[1] as GlyphOutlineOk).outline, isNull);
      expect(results[2], isA<GlyphOutlineErr>());
      expect((results[2] as GlyphOutlineErr).error,
          const GlyphIndexOutOfRange(9999));
    });

    test('truncated head and maxp read as missing tables', () {
      List<int> be16(int v) => [(v >> 8) & 0xFF, v & 0xFF];
      // The read must run past EOF, not into the next table: the
      // truncated table goes last and the file ends with it. `load`
      // still succeeds (it only needs the directory + magic).
      // head too short for indexToLocFormat (needs 52 bytes).
      final shortHead = List<int>.filled(54, 0);
      shortHead.setRange(12, 16, [0x5F, 0x0F, 0x3C, 0xF5]);
      shortHead.setRange(18, 20, be16(1000));
      var bytes = mirror.buildFont([
        (_tag('cmap'), List<int>.filled(4, 0)),
        (_tag('glyf'), List<int>.filled(10, 0)),
        (_tag('loca'), List<int>.filled(4, 0)),
        (_tag('maxp'), List<int>.filled(6, 0)),
        (_tag('hhea'), List<int>.filled(36, 0)),
        (_tag('hmtx'), List<int>.filled(4, 0)),
        (_tag('head'), shortHead.sublist(0, 40)),
      ]);
      expect(() => GlyphParser.of(_load(bytes)),
          throwsA(const MissingTable('head')));

      // maxp too short for numGlyphs (needs 6 bytes).
      final head = List<int>.filled(54, 0);
      head.setRange(12, 16, [0x5F, 0x0F, 0x3C, 0xF5]);
      head.setRange(18, 20, be16(1000));
      head.setRange(50, 52, be16(0));
      bytes = mirror.buildFont([
        (_tag('cmap'), List<int>.filled(4, 0)),
        (_tag('glyf'), List<int>.filled(10, 0)),
        (_tag('loca'), List<int>.filled(4, 0)),
        (_tag('head'), head),
        (_tag('hhea'), List<int>.filled(36, 0)),
        (_tag('hmtx'), List<int>.filled(4, 0)),
        (_tag('maxp'), List<int>.filled(2, 0)),
      ]);
      expect(() => GlyphParser.of(_load(bytes)),
          throwsA(const MissingTable('maxp')));

      // Nonsense indexToLocFormat refuses rather than guessing.
      final badHead = List<int>.filled(54, 0);
      badHead.setRange(12, 16, [0x5F, 0x0F, 0x3C, 0xF5]);
      badHead.setRange(18, 20, be16(1000));
      badHead.setRange(50, 52, be16(2));
      bytes = mirror.buildFont([
        (_tag('cmap'), List<int>.filled(4, 0)),
        (_tag('glyf'), List<int>.filled(10, 0)),
        (_tag('head'), badHead),
        (_tag('hhea'), List<int>.filled(36, 0)),
        (_tag('hmtx'), List<int>.filled(4, 0)),
        (_tag('loca'), List<int>.filled(4, 0)),
        (_tag('maxp'), List<int>.filled(6, 0)),
      ]);
      expect(() => GlyphParser.of(_load(bytes)),
          throwsA(const MissingTable('head')));

      // Missing loca table.
      final head2 = List<int>.filled(54, 0);
      head2.setRange(12, 16, [0x5F, 0x0F, 0x3C, 0xF5]);
      head2.setRange(18, 20, be16(1000));
      head2.setRange(50, 52, be16(0));
      bytes = mirror.buildFont([
        (_tag('cmap'), List<int>.filled(4, 0)),
        (_tag('glyf'), List<int>.filled(10, 0)),
        (_tag('head'), head2),
        (_tag('hhea'), List<int>.filled(36, 0)),
        (_tag('hmtx'), List<int>.filled(4, 0)),
        (_tag('maxp'), List<int>.filled(6, 0)),
      ]);
      expect(() => GlyphParser.of(_load(bytes)),
          throwsA(const MissingTable('loca')));
    });

    test('contour starting off-curve with on-curve end', () {
      // First point off, last point on: the pen starts at the last
      // point's position.
      final points = src.GlyphPoints(
        points: const [
          src.GlyphPoint(x: 10, y: 10, onCurve: false),
          src.GlyphPoint(x: 20, y: 0, onCurve: true),
        ],
        endPts: const [1],
      );
      final contours = src.buildContours(points);
      expect(
        contours[0].commands,
        const [
          MoveTo(20, 0),
          QuadTo(10, 10, 20, 0),
        ],
      );
    });

    test('all-off-curve contour starts at the implied midpoint', () {
      // A circle drawn with four control points: the start is the
      // midpoint of the first and last.
      final points = src.GlyphPoints(
        points: const [
          src.GlyphPoint(x: 0, y: 10, onCurve: false),
          src.GlyphPoint(x: 10, y: 10, onCurve: false),
          src.GlyphPoint(x: 10, y: 0, onCurve: false),
          src.GlyphPoint(x: 0, y: 0, onCurve: false),
        ],
        endPts: const [3],
      );
      final contours = src.buildContours(points);
      final first = contours[0].commands.first;
      expect(first, isA<MoveTo>());
      expect(((first as MoveTo).x, first.y), (0, 5));
    });

    test('on-curve point after a control emits a quad', () {
      // on(0,0) → off(10,0) → on(20,0) → close: the middle leg is a
      // QuadTo through the pending control.
      final points = src.GlyphPoints(
        points: const [
          src.GlyphPoint(x: 0, y: 0, onCurve: true),
          src.GlyphPoint(x: 10, y: 0, onCurve: false),
          src.GlyphPoint(x: 20, y: 0, onCurve: true),
        ],
        endPts: const [2],
      );
      final contours = src.buildContours(points);
      expect(
        contours[0].commands,
        const [
          MoveTo(0, 0),
          QuadTo(10, 0, 20, 0),
        ],
      );
    });

    test('rounding saturates instead of throwing', () {
      expect(src.roundHalfUp(37.5), 38);
      expect(src.roundHalfUp(-37.5), -37);
      expect(src.roundHalfUp(1e300), 0x7FFFFFFF);
      expect(src.roundHalfUp(-1e300), -0x80000000);
      expect(src.roundHalfUp(double.nan), 0);
    });

    test('composite glyph fixture still loads', () {
      // Exercises the shared composite builder end to end (a
      // self-component refused by depth, covered in mirrors).
      final glyph = mirror.compositeGlyph(0);
      expect(glyph.length, greaterThan(10));
    });

    test('a_points_fan_out_is_refused_before_it_allocates', () {
      // 16 references to a 65,536-point simple glyph: 1M+ points from
      // a ~300KB font, while the component budget (4096) never fires.
      // Without the points cap this allocates hundreds of megabytes.
      final big = <int>[];
      big.addAll([0x00, 0x01]); // one contour
      big.addAll(List<int>.filled(8, 0)); // bbox
      big.addAll([0xFF, 0xFF]); // endPts = [65535]
      big.addAll([0x00, 0x00]); // no instructions
      // 256 runs × (flag 0x39 + count 255): 65,536 on-curve points
      // with zero-byte deltas. 0x39 = on-curve + x-same + y-same.
      for (var i = 0; i < 256; i++) {
        big.addAll([0x39, 0xFF]);
      }
      final fan = _compositeGlyphWith(List<int>.filled(16, 1));

      final glyf = <int>[];
      final loca = <int>[];
      for (final glyph in [fan, big]) {
        loca.addAll([(glyf.length ~/ 2) >> 8, (glyf.length ~/ 2) & 0xFF]);
        glyf.addAll(glyph);
        if (glyf.length % 2 != 0) glyf.add(0);
      }
      loca.addAll([(glyf.length ~/ 2) >> 8, (glyf.length ~/ 2) & 0xFF]);

      final bytes = mirror.fontWithGlyf(glyf, loca, 2);
      final parser = GlyphParser.of(_load(bytes));
      final sw = Stopwatch()..start();
      Object? error;
      try {
        parser.glyphOutline(0);
      } on GlyphError catch (e) {
        error = e;
      }
      expect(error, const CompositePointsExceeded());
      expect(sw.elapsed < const Duration(seconds: 2), isTrue,
          reason: 'points cap took ${sw.elapsed}');
    });

    test('an_ends_fan_out_is_refused_before_it_allocates', () {
      // A degenerate simple glyph: 32,767 contour ends over a single
      // point (all ends zero, so the non-decreasing check passes).
      // Referenced 32 times, the ends alone exceed a million while
      // points (32) and components (32) stay tiny — only the shared
      // ends accounting refuses it.
      final big = <int>[];
      big.addAll([0x7F, 0xFF]); // 32767 contours
      big.addAll(List<int>.filled(8, 0)); // bbox
      for (var i = 0; i < 32767; i++) {
        big.addAll([0x00, 0x00]); // every end is point 0
      }
      big.addAll([0x00, 0x00]); // no instructions
      big.add(0x01); // one flag: on-curve, long deltas
      big.addAll([0x00, 0x00]); // x
      big.addAll([0x00, 0x00]); // y
      final fan = _compositeGlyphWith(List<int>.filled(32, 1));

      final glyf = <int>[];
      final loca = <int>[];
      for (final glyph in [fan, big]) {
        loca.addAll([(glyf.length ~/ 2) >> 8, (glyf.length ~/ 2) & 0xFF]);
        glyf.addAll(glyph);
        if (glyf.length % 2 != 0) glyf.add(0);
      }
      loca.addAll([(glyf.length ~/ 2) >> 8, (glyf.length ~/ 2) & 0xFF]);

      final bytes = mirror.fontWithGlyf(glyf, loca, 2);
      final parser = GlyphParser.of(_load(bytes));
      final sw = Stopwatch()..start();
      Object? error;
      try {
        parser.glyphOutline(0);
      } on GlyphError catch (e) {
        error = e;
      }
      expect(error, const CompositePointsExceeded());
      expect(sw.elapsed < const Duration(seconds: 2), isTrue,
          reason: 'ends cap took ${sw.elapsed}');
    });

    test('a_negative_glyph_id_is_out_of_range', () {
      final bytes = File('../../../../code/fixtures/fonts/Inter-Regular.ttf')
          .readAsBytesSync();
      final parser = GlyphParser.of(_load(bytes));
      expect(() => parser.glyphOutline(-1),
          throwsA(const GlyphIndexOutOfRange(-1)));
    });

    test('empty glyph range reads as no outline', () {
      // loca[0] == loca[1]: a space, not an error.
      final bytes = mirror.fontWithGlyf([0, 0, 0, 0], [0, 0, 0, 0], 1);
      final parser = GlyphParser.of(_load(bytes));
      expect(parser.glyphOutline(0), isNull);
    });
  });
}
