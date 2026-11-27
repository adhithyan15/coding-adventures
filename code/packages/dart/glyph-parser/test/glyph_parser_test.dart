/// Mirror of the reference crate's test modules.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_font_parser/font_parser.dart' as font_parser;
import 'package:coding_adventures_glyph_parser/glyph_parser.dart';
import 'package:coding_adventures_glyph_parser/src/glyph_parser.dart' as src;
import 'package:test/test.dart';

/// FNV-1a, mirroring `fnv1a` in the generator exactly.
/// Dart ints already wrap mod 2^64; only the final hex needs
/// unsigned formatting (a negative int64 would print with `-`).
String fnv1a(String text) {
  var hash = 0xCBF29CE484222325;
  for (final byte in utf8.encode(text)) {
    hash ^= byte;
    hash = hash * 0x100000001B3;
  }
  final hi = (hash >> 32) & 0xFFFFFFFF;
  final lo = hash & 0xFFFFFFFF;
  return '${hi.toRadixString(16).padLeft(8, '0')}'
      '${lo.toRadixString(16).padLeft(8, '0')}';
}

class _Decoded {
  const _Decoded({
    required this.bounds,
    required this.endPts,
    required this.points,
  });

  final BoundingBox bounds;
  final List<int> endPts;
  final List<src.GlyphPoint> points;
}

/// `null` is a glyph with no outline, which fontTools reports as
/// `numberOfContours == 0` and we report as an empty `loca` range.
typedef _Record = _Decoded?;

/// The canonical encoding both sides agree to hash.
///
/// Must match `canonical()` in the generator character for character; any
/// divergence here shows up as every glyph failing at once, which is at
/// least an unmistakable signal.
String canonical(_Record record) {
  if (record == null) return 'EMPTY';
  final bounds =
      '${record.bounds.xMin},${record.bounds.yMin},${record.bounds.xMax},${record.bounds.yMax}';
  final ends = record.endPts.map((e) => e.toString()).join(',');
  final points =
      record.points.map((p) => '${p.x},${p.y},${p.onCurve ? 1 : 0}').join(';');
  return '$bounds|$ends|$points';
}

/// Decode a glyph to the stage the oracle describes: points, not commands.
///
/// Deliberately stops short of `buildContours`. The oracle's job is the
/// transcription -- offsets, flags, deltas, composite transforms -- and
/// comparing at this stage means a mismatch points at the byte-level bug
/// rather than at curve construction. Command emission is covered by the
/// unit tests, where the expected shapes can be written out by hand.
_Record decode(GlyphParser parser, int glyphId) {
  final data = parser.glyphData(glyphId);
  if (data == null) return null;
  final points = parser.decodePoints(glyphId, 0, src.Budget());
  if (points.points.isEmpty) return null;
  return _Decoded(
    bounds: BoundingBox(
      xMin: _readI16(data, 2),
      yMin: _readI16(data, 4),
      xMax: _readI16(data, 6),
      yMax: _readI16(data, 8),
    ),
    endPts: points.endPts,
    points: points.points,
  );
}

int _readI16(List<int> buf, int offset) =>
    (((buf[offset] << 8) | buf[offset + 1]) & 0xFFFF).toSigned(16);

/// One font's expectations, as read out of the fixture.
class _Expected {
  _Expected({
    required this.key,
    required this.path,
    required this.numGlyphs,
    required this.locaFormat,
  });

  final String key;
  final String path;
  final int numGlyphs;
  final int locaFormat;
  final List<String> digests = [];
  final List<(int, String)> sampled = [];
}

List<_Expected> parseOracle(String text) {
  final fonts = <_Expected>[];
  for (var line in text.split('\n')) {
    line = line.trim();
    if (line.isEmpty || line.startsWith('#')) continue;
    final parts = line.split(RegExp(r'\s+'));
    final [kind, ...rest] = parts;
    switch (kind) {
      case 'FONT':
        fonts.add(_Expected(
          key: rest[0],
          path: rest[1],
          numGlyphs: int.parse(rest[2]),
          locaFormat: int.parse(rest[3]),
        ));
      case 'D':
        fonts.last.digests.add(rest[0]);
      case 'G':
        fonts.last.sampled.add((int.parse(rest[0]), rest.sublist(1).join(' ')));
      default:
        throw StateError('unrecognised oracle line: $kind');
    }
  }
  if (fonts.isEmpty) throw StateError('oracle fixture parsed to nothing');
  return fonts;
}

/// Re-encode a decoded record in the fixture's `G` line form, so a failure
/// prints the two side by side rather than a pair of digests.
String asGLine(_Record record) {
  if (record == null) return 'EMPTY';
  final bounds =
      '${record.bounds.xMin} ${record.bounds.yMin} ${record.bounds.xMax} ${record.bounds.yMax}';
  final ends = record.endPts.map((e) => e.toString()).join(',');
  final points =
      record.points.map((p) => '${p.x},${p.y},${p.onCurve ? 1 : 0}').join(';');
  return '$bounds $ends $points';
}

/// Assemble a font file around a set of tables.
///
/// A real table directory, so `font-parser`'s lookup is exercised rather
/// than bypassed: a test that hands the parser a pre-sliced `glyf` would
/// not notice if the offset arithmetic that finds it were wrong.
Uint8List buildFont(List<(List<int>, List<int>)> tables) {
  final font = <int>[];
  void u32(int v) {
    font.addAll(
        [(v >> 24) & 0xFF, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF]);
  }

  void u16(int v) {
    font.addAll([(v >> 8) & 0xFF, v & 0xFF]);
  }

  u32(0x00010000); // sfntVersion
  u16(tables.length);
  font.addAll([0, 0, 0, 0, 0, 0]); // searchRange/entrySelector/rangeShift

  var offset = 12 + tables.length * 16;
  final directory = <int>[];
  final body = <int>[];
  for (final (tag, data) in tables) {
    directory.addAll(tag);
    directory.addAll([0, 0, 0, 0]); // checksum: unchecked
    final o = offset;
    directory.addAll(
        [(o >> 24) & 0xFF, (o >> 16) & 0xFF, (o >> 8) & 0xFF, o & 0xFF]);
    final l = data.length;
    directory.addAll(
        [(l >> 24) & 0xFF, (l >> 16) & 0xFF, (l >> 8) & 0xFF, l & 0xFF]);
    offset += data.length;
    body.addAll(data);
  }
  font.addAll(directory);
  font.addAll(body);
  return Uint8List.fromList(font);
}

List<int> _be16(int v) => [(v >> 8) & 0xFF, v & 0xFF];
List<int> _be32(int v) => [
      (v >> 24) & 0xFF,
      (v >> 16) & 0xFF,
      (v >> 8) & 0xFF,
      v & 0xFF,
    ];

/// The smallest font that loads, with `glyf`/`loca` supplied by the caller.
Uint8List fontWithGlyf(List<int> glyf, List<int> loca, int numGlyphs) {
  final head = List<int>.filled(54, 0);
  head.setRange(12, 16, _be32(0x5F0F3CF5)); // magic
  head.setRange(18, 20, _be16(1000)); // unitsPerEm
  head.setRange(50, 52, _be16(0)); // indexToLocFormat: short

  final maxp = List<int>.filled(6, 0);
  maxp.setRange(4, 6, _be16(numGlyphs));

  List<int> tag(String s) => s.codeUnits;
  return buildFont([
    (tag('cmap'), List<int>.filled(4, 0)),
    (tag('glyf'), glyf),
    (tag('head'), head),
    (tag('hhea'), List<int>.filled(36, 0)),
    (tag('hmtx'), List<int>.filled(4, 0)),
    (tag('loca'), loca),
    (tag('maxp'), maxp),
  ]);
}

/// One composite glyph whose only component is [componentId].
List<int> compositeGlyph(int componentId) {
  final glyph = <int>[];
  glyph.addAll(_be16(-1 & 0xFFFF)); // numberOfContours < 0
  glyph.addAll(List<int>.filled(8, 0)); // bounding box
  // ARG_1_AND_2_ARE_WORDS | ARGS_ARE_XY_VALUES, and no MORE_COMPONENTS.
  glyph.addAll(_be16(0x0003));
  glyph.addAll(_be16(componentId));
  glyph.addAll(_be16(0)); // dx
  glyph.addAll(_be16(0)); // dy
  return glyph;
}

/// A glyph with N components, for building a fan-out chain.
List<int> compositeGlyphWith(List<int> components) {
  const moreComponents = 0x0020;
  final glyph = <int>[];
  glyph.addAll(_be16(-1 & 0xFFFF));
  glyph.addAll(List<int>.filled(8, 0));
  for (var i = 0; i < components.length; i++) {
    var flags = 0x0003; // words + xy values
    if (i + 1 < components.length) flags |= moreComponents;
    glyph.addAll(_be16(flags));
    glyph.addAll(_be16(components[i]));
    glyph.addAll(_be16(0));
    glyph.addAll(_be16(0));
  }
  return glyph;
}

void main() {
  group('oracle', () {
    test('every_glyph_matches_fonttools', () {
      final oracleText =
          File('../../rust/glyph-parser/tests/fixtures/oracle.txt')
              .readAsStringSync();
      var total = 0;

      for (final fontSpec in parseOracle(oracleText)) {
        final bytes = File('../../../../${fontSpec.path}').readAsBytesSync();
        final font = font_parser.load(bytes);
        final parser = GlyphParser.of(font);

        // If these disagree the glyph loop is meaningless -- every offset
        // would be read from the wrong table format.
        expect(parser.numGlyphs, fontSpec.numGlyphs,
            reason: '${fontSpec.key}: numGlyphs');
        expect(font.indexToLocFormat(), fontSpec.locaFormat,
            reason: '${fontSpec.key}: indexToLocFormat');
        expect(fontSpec.digests.length, fontSpec.numGlyphs,
            reason:
                '${fontSpec.key}: oracle should carry one digest per glyph');

        // Diagnosis: the sampled glyphs, compared in full.
        for (final (id, expected) in fontSpec.sampled) {
          final record = decode(parser, id);
          expect(asGLine(record), expected,
              reason: '${fontSpec.key}: glyph $id differs from fontTools');
        }
        // Coverage: every glyph, not a sample.
        for (var id = 0; id < fontSpec.digests.length; id++) {
          final record = decode(parser, id);
          expect(fnv1a(canonical(record)), fontSpec.digests[id],
              reason:
                  '${fontSpec.key}: glyph $id decodes differently to fontTools');
          total += 1;
        }
      }

      // Guards against the fixture silently emptying out and the whole test
      // passing by checking nothing.
      expect(total > 4000, isTrue,
          reason: 'expected thousands of glyphs, checked $total');
    });
  });

  group('reference', () {
    test('a_self_referential_composite_is_refused_rather_than_recursing', () {
      // Glyph 0 is a composite whose component is glyph 0. Without the depth
      // guard this recurses until the stack runs out -- turning a malformed
      // download into a crash, which is the whole reason the guard exists.
      final glyph = compositeGlyph(0);
      final loca = [0, glyph.length ~/ 2].expand(_be16).toList();
      final bytes = fontWithGlyf(glyph, loca, 1);

      final font = font_parser.load(bytes);
      final parser = GlyphParser.of(font);
      expect(() => parser.glyphOutline(0),
          throwsA(const CompositeDepthExceeded()));
    });

    test('a_wide_composite_tree_is_refused_before_it_burns_the_cpu', () {
      // The depth limit bounds the HEIGHT of the composite tree and says
      // nothing about its width. This font stays comfortably INSIDE the
      // depth limit -- nine levels, one less than the cap -- and is eight
      // wide at every level: 8^9, over 134 million component resolutions,
      // from a few hundred bytes. The depth guard never fires, so on its own
      // it waves this straight through and the process hangs.
      //
      // Staying under the cap is the whole point of the test. A chain that
      // tripped the depth limit would pass while proving nothing about
      // breadth.
      //
      // Each glyph N references glyph N+1 eight times; the last is a real
      // simple glyph so nothing fails for an unrelated reason.
      const levels = 9;
      final glyphs = <List<int>>[];
      for (var level = 0; level < levels; level++) {
        glyphs.add(compositeGlyphWith(List<int>.filled(8, level + 1)));
      }
      // The leaf: a single on-curve point, so it decodes without error.
      final leaf = <int>[];
      leaf.addAll(_be16(1)); // one contour
      leaf.addAll(List<int>.filled(8, 0)); // bbox
      leaf.addAll(_be16(0)); // endPts = [0]
      leaf.addAll(_be16(0)); // no instructions
      leaf.add(0x01); // one flag: on-curve, long deltas
      leaf.addAll(_be16(0)); // x
      leaf.addAll(_be16(0)); // y
      glyphs.add(leaf);

      final glyf = <int>[];
      final loca = <int>[];
      for (final glyph in glyphs) {
        loca.addAll(_be16(glyf.length ~/ 2));
        glyf.addAll(glyph);
        // `loca` is 2-byte aligned in the short format.
        if (glyf.length % 2 != 0) glyf.add(0);
      }
      loca.addAll(_be16(glyf.length ~/ 2));

      final numGlyphs = glyphs.length;
      final bytes = fontWithGlyf(glyf, loca, numGlyphs);
      expect(bytes.length < 2000, isTrue,
          reason: 'the whole attack is ${bytes.length} bytes');

      final font = font_parser.load(bytes);
      final parser = GlyphParser.of(font);

      final sw = Stopwatch()..start();
      Object? error;
      try {
        parser.glyphOutline(0);
      } on GlyphError catch (e) {
        error = e;
      }
      final elapsed = sw.elapsed;

      expect(error, const CompositeBudgetExceeded());
      // The point is not merely that it returns an error -- a guard that
      // fires after a billion iterations is not a guard. It has to be fast.
      expect(elapsed < const Duration(seconds: 2), isTrue,
          reason:
              'budget check took $elapsed; it should refuse almost immediately');
    });

    test('a_glyph_id_past_the_end_is_an_error_not_a_silent_empty', () {
      final glyph = compositeGlyph(0);
      final loca = [0, glyph.length ~/ 2].expand(_be16).toList();
      final bytes = fontWithGlyf(glyph, loca, 1);
      final font = font_parser.load(bytes);
      final parser = GlyphParser.of(font);

      // Returning null here would be indistinguishable from a space, and
      // a subsetter asking for a glyph that does not exist has a bug worth
      // hearing about.
      expect(
          () => parser.glyphOutline(7), throwsA(const GlyphIndexOutOfRange(7)));
    });

    test('a_font_without_glyf_reports_an_unsupported_format', () {
      // An OTF with CFF outlines is a legitimate font we simply do not read.
      // It should say so, rather than claim the file is corrupt.
      final head = List<int>.filled(54, 0);
      head.setRange(12, 16, _be32(0x5F0F3CF5));
      head.setRange(18, 20, _be16(1000));
      List<int> tag(String s) => s.codeUnits;
      final bytes = buildFont([
        (tag('cmap'), List<int>.filled(4, 0)),
        (tag('head'), head),
        (tag('hhea'), List<int>.filled(36, 0)),
        (tag('hmtx'), List<int>.filled(4, 0)),
        (tag('maxp'), List<int>.filled(6, 0)),
      ]);
      final font = font_parser.load(bytes);
      expect(
          () => GlyphParser.of(font), throwsA(const UnsupportedFontFormat()));
    });

    test('f2dot14_reads_the_documented_values', () {
      // From the OpenType spec's own worked examples.
      expect(src.f2dot14(0x7000), 1.75);
      expect(src.f2dot14(0x0001), 1.0 / 16384.0);
      expect(src.f2dot14(0x0000), 0.0);
      expect(src.f2dot14(-16384), -1.0);
    });

    test('read_delta_covers_all_four_flag_combinations', () {
      final data = [0x05, 0x00, 0x10, 0xFF, 0xFF];

      // short + positive: one byte, taken as written.
      var cursor = src.Cursor(0);
      expect(src.readDelta(data, cursor, true, true), 5);
      expect(cursor.offset, 1);

      // short + negative: one byte, negated.
      cursor = src.Cursor(0);
      expect(src.readDelta(data, cursor, true, false), -5);

      // not short + "same": no bytes consumed at all. This is the row that
      // desynchronises every later read when it is treated as a value.
      cursor = src.Cursor(2);
      expect(src.readDelta(data, cursor, false, true), 0);
      expect(cursor.offset, 2);

      // not short + not same: a signed 16-bit delta.
      cursor = src.Cursor(3);
      expect(src.readDelta(data, cursor, false, false), -1);
      expect(cursor.offset, 5);
    });

    test('a_run_of_straight_lines_becomes_line_commands', () {
      final square = src.GlyphPoints(
        points: const [
          src.GlyphPoint(x: 0, y: 0, onCurve: true),
          src.GlyphPoint(x: 10, y: 0, onCurve: true),
          src.GlyphPoint(x: 10, y: 10, onCurve: true),
          src.GlyphPoint(x: 0, y: 10, onCurve: true),
        ],
        endPts: const [3],
      );
      final contours = src.buildContours(square);
      expect(contours.length, 1);
      expect(
        contours[0].commands,
        const [
          MoveTo(0, 0),
          LineTo(10, 0),
          LineTo(10, 10),
          LineTo(0, 10),
        ],
      );
    });

    test('two_off_curve_points_get_the_implied_midpoint_back', () {
      // on(0,0) → off(10,10) → off(20,0) → back to start.
      // The font omits the on-curve point at (15,5) between the two controls.
      final points = src.GlyphPoints(
        points: const [
          src.GlyphPoint(x: 0, y: 0, onCurve: true),
          src.GlyphPoint(x: 10, y: 10, onCurve: false),
          src.GlyphPoint(x: 20, y: 0, onCurve: false),
        ],
        endPts: const [2],
      );
      final contours = src.buildContours(points);
      expect(
        contours[0].commands,
        const [
          MoveTo(0, 0),
          // The implied point, restored:
          QuadTo(10, 10, 15, 5),
          // and the closing curve back to the start.
          QuadTo(20, 0, 0, 0),
        ],
      );
    });

    test('contour_ends_beyond_the_point_array_are_rejected', () {
      final broken = src.GlyphPoints(
        points: const [src.GlyphPoint(x: 0, y: 0, onCurve: true)],
        endPts: const [7],
      );
      expect(
          () => src.buildContours(broken), throwsA(const MalformedContour()));
    });
  });
}
