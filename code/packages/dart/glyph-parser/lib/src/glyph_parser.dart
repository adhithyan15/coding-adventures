/// FNT02 — Glyph outlines from `glyf` and `loca`.
///
/// FNT00 (`font_parser`) answers *how wide is this glyph*. This
/// package answers *what shape is it*: the actual contours, in font
/// design units, ready for a rasteriser or an SVG/PDF path.
///
/// A glyph is a list of closed contours. Each contour is a loop of
/// points, and each point is either **on** the curve or **off** it.
/// Two consecutive OFF points imply an ON point exactly halfway
/// between them; TrueType omits it to save bytes and the decoder
/// must put it back.
///
/// `loca[gid]` is where glyph `gid` starts inside `glyf` and
/// `loca[gid + 1]` is where it ends; equal offsets mean the glyph is
/// EMPTY (a space), not an error. `loca` comes in two formats chosen
/// by `head.indexToLocFormat`: `u16` entries storing *half* the real
/// offset, or `u32` entries storing it directly.
///
/// Composite glyphs (`á` = `a` + `acute`, shifted) are resolved
/// recursively and flattened; the caller never learns a glyph was
/// composite.
library;

import 'dart:typed_data';

import 'package:coding_adventures_font_parser/font_parser.dart' as font_parser;

// ─────────────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────────────

/// Everything that can go wrong reading an outline.
///
/// These all mean "this font file is malformed" or "this font is not the kind
/// of font we parse". None of them is a condition a caller retries out of.
sealed class GlyphError implements Exception {
  const GlyphError();

  /// The reference's `Display` text, byte for byte.
  String get message;
}

/// The font stores outlines in `CFF `/`CFF2` (PostScript), not `glyf`.
/// A different format, not a broken one — worth its own variant so callers
/// can fall back rather than report corruption.
final class UnsupportedFontFormat extends GlyphError {
  const UnsupportedFontFormat();

  @override
  String get message =>
      'font has no `glyf` outlines (CFF fonts are not supported)';

  @override
  bool operator ==(Object other) => other is UnsupportedFontFormat;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'GlyphError: $message';
}

/// `glyph_id >= maxp.numGlyphs`.
final class GlyphIndexOutOfRange extends GlyphError {
  const GlyphIndexOutOfRange(this.glyphId);

  final int glyphId;

  @override
  String get message => 'glyph id $glyphId is out of range';

  @override
  bool operator ==(Object other) =>
      other is GlyphIndexOutOfRange && other.glyphId == glyphId;

  @override
  int get hashCode => glyphId;

  @override
  String toString() => 'GlyphError: $message';
}

/// Point count disagrees with the contour end-point array.
final class MalformedContour extends GlyphError {
  const MalformedContour();

  @override
  String get message => 'glyph points disagree with its contour ends';

  @override
  bool operator ==(Object other) => other is MalformedContour;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'GlyphError: $message';
}

/// A composite record runs off the end of the glyph's bytes.
final class MalformedComposite extends GlyphError {
  const MalformedComposite();

  @override
  String get message => 'composite glyph record is truncated';

  @override
  bool operator ==(Object other) => other is MalformedComposite;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'GlyphError: $message';
}

/// Composites nested deeper than [maxCompositeDepth].
final class CompositeDepthExceeded extends GlyphError {
  const CompositeDepthExceeded();

  @override
  String get message =>
      'composite nesting deeper than $maxCompositeDepth levels';

  @override
  bool operator ==(Object other) => other is CompositeDepthExceeded;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'GlyphError: $message';
}

/// One glyph tried to resolve more than [maxCompositeComponents]
/// components in total.
final class CompositeBudgetExceeded extends GlyphError {
  const CompositeBudgetExceeded();

  @override
  String get message =>
      'glyph resolves more than $maxCompositeComponents components';

  @override
  bool operator ==(Object other) => other is CompositeBudgetExceeded;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'GlyphError: $message';
}

/// One glyph tried to accumulate more than [maxTotalPoints] decoded
/// points (or contour ends — see below) in total.
///
/// Dart-lane hardening with no reference counterpart: the component
/// budget bounds how many components resolve, but a single simple
/// glyph can legitimately hold 65,536 points, so 4,096 of those is a
/// ~268M-point allocation from a sub-megabyte font. Contour ends
/// share the same budget: a degenerate simple glyph can equally
/// hold 32,767 ends over a single point, and those would otherwise
/// fan out unchecked the same way. Real fonts peak near 200 points
/// and a handful of contours (measured across the whole oracle
/// fixture), so this cap only ever fires on hostile input.
final class CompositePointsExceeded extends GlyphError {
  const CompositePointsExceeded();

  @override
  String get message => 'glyph resolves more than $maxTotalPoints points';

  @override
  bool operator ==(Object other) => other is CompositePointsExceeded;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'GlyphError: $message';
}

/// A table this package requires is absent.
final class MissingTable extends GlyphError {
  const MissingTable(this.table);

  final String table;

  @override
  String get message => 'font is missing the `$table` table';

  @override
  bool operator ==(Object other) =>
      other is MissingTable && other.table == table;

  @override
  int get hashCode => table.hashCode;

  @override
  String toString() => 'GlyphError: $message';
}

/// A `REPEAT_FLAG` run extends past the end of the flag array.
final class InvalidFlagRun extends GlyphError {
  const InvalidFlagRun();

  @override
  String get message => 'flag repeat run extends past the flag array';

  @override
  bool operator ==(Object other) => other is InvalidFlagRun;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'GlyphError: $message';
}

/// A read ran past the end of the buffer.
final class BufferTooShort extends GlyphError {
  const BufferTooShort();

  @override
  String get message => 'read past the end of the glyph data';

  @override
  bool operator ==(Object other) => other is BufferTooShort;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'GlyphError: $message';
}

/// How deep composite references may nest before we refuse.
///
/// Real fonts reach two or three. The limit exists because a font is untrusted
/// input: a glyph that references itself would otherwise recurse until the
/// stack runs out, turning a malformed download into a crash.
const int maxCompositeDepth = 10;

/// How many component references one glyph may resolve in total.
///
/// The depth limit alone does not bound the work: depth caps the *height* of
/// the tree and says nothing about its width. A glyph whose ten levels each
/// fan out to eight components is a few hundred bytes of font and
/// 8^10 -- over a billion -- component resolutions, which hangs the process
/// just as effectively as unbounded recursion, without ever exceeding depth 10.
///
/// So the budget counts the whole tree, not one path through it. Real
/// composites resolve a handful of components; four thousand is far beyond any
/// legitimate glyph and still returns instantly.
const int maxCompositeComponents = 4096;

/// How many decoded points (plus contour ends, which share the
/// budget) one glyph may accumulate in total.
///
/// Dart-lane hardening (see [CompositePointsExceeded]): without it a
/// hostile font resolves 4,096 maximum-size simple glyphs into ~268M
/// points. One million is ~5000x above the largest real-world glyph
/// in the oracle fixture (190 points) while bounding worst-case
/// allocation to tens of megabytes.
const int maxTotalPoints = 1000000;

// ─────────────────────────────────────────────────────────────────────────────
// The outline types
// ─────────────────────────────────────────────────────────────────────────────

/// A glyph's design-space bounding box, copied from the glyph header.
///
/// TrueType does not require this to be tight, so treat it as a bound rather
/// than a measurement.
final class BoundingBox {
  const BoundingBox({
    this.xMin = 0,
    this.yMin = 0,
    this.xMax = 0,
    this.yMax = 0,
  });

  final int xMin;
  final int yMin;
  final int xMax;
  final int yMax;

  @override
  bool operator ==(Object other) =>
      other is BoundingBox &&
      other.xMin == xMin &&
      other.yMin == yMin &&
      other.xMax == xMax &&
      other.yMax == yMax;

  @override
  int get hashCode => Object.hash(xMin, yMin, xMax, yMax);

  @override
  String toString() => 'BoundingBox($xMin, $yMin, $xMax, $yMax)';
}

/// One drawing command.
///
/// There is no cubic: TrueType outlines are quadratic, and inventing a
/// cubic representation would mean every consumer converting back.
sealed class GlyphCommand {
  const GlyphCommand();
}

final class MoveTo extends GlyphCommand {
  const MoveTo(this.x, this.y);

  final int x;
  final int y;

  @override
  bool operator ==(Object other) =>
      other is MoveTo && other.x == x && other.y == y;

  @override
  int get hashCode => Object.hash(x, y);

  @override
  String toString() => 'MoveTo($x, $y)';
}

final class LineTo extends GlyphCommand {
  const LineTo(this.x, this.y);

  final int x;
  final int y;

  @override
  bool operator ==(Object other) =>
      other is LineTo && other.x == x && other.y == y;

  @override
  int get hashCode => Object.hash(x, y);

  @override
  String toString() => 'LineTo($x, $y)';
}

final class QuadTo extends GlyphCommand {
  const QuadTo(this.cx, this.cy, this.x, this.y);

  final int cx;
  final int cy;
  final int x;
  final int y;

  @override
  bool operator ==(Object other) =>
      other is QuadTo &&
      other.cx == cx &&
      other.cy == cy &&
      other.x == x &&
      other.y == y;

  @override
  int get hashCode => Object.hash(cx, cy, x, y);

  @override
  String toString() => 'QuadTo($cx, $cy, $x, $y)';
}

/// One closed subpath.
///
/// Begins with exactly one [MoveTo]. The closing segment back to the start is
/// implicit — TrueType contours are always closed.
final class Contour {
  const Contour([this.commands = const []]);

  final List<GlyphCommand> commands;

  @override
  bool operator ==(Object other) =>
      other is Contour && _listEquals(other.commands, commands);

  @override
  int get hashCode => Object.hashAll(commands);

  @override
  String toString() => 'Contour($commands)';
}

/// A glyph outline, flattened: composites have already been resolved.
///
/// All coordinates are in font design units, the same space as FNT00's
/// metrics. To draw at `N` pixels with `units_per_em = U`, scale by `N / U`.
/// That scaling belongs to the rasteriser, not here.
final class GlyphOutline {
  const GlyphOutline({
    required this.glyphId,
    this.bounds = const BoundingBox(),
    this.contours = const [],
  });

  final int glyphId;
  final BoundingBox bounds;
  final List<Contour> contours;

  @override
  bool operator ==(Object other) =>
      other is GlyphOutline &&
      other.glyphId == glyphId &&
      other.bounds == bounds &&
      _listEquals(other.contours, contours);

  @override
  int get hashCode => Object.hash(glyphId, bounds, Object.hashAll(contours));

  @override
  String toString() =>
      'GlyphOutline($glyphId, $bounds, ${contours.length} contours)';
}

/// One glyph's outcome from [GlyphParser.glyphOutlines]: the outline
/// (`null` when empty) or the error that refused it.
sealed class GlyphOutlineResult {
  const GlyphOutlineResult();
}

final class GlyphOutlineOk extends GlyphOutlineResult {
  const GlyphOutlineOk(this.outline);

  final GlyphOutline? outline;
}

final class GlyphOutlineErr extends GlyphOutlineResult {
  const GlyphOutlineErr(this.error);

  final GlyphError error;
}

bool _listEquals<T>(List<T> a, List<T> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// A decoded point, before it becomes drawing commands.
///
/// This is the representation composites are built in: transforming a
/// component means transforming its points, and only the final flattened point
/// set is turned into commands.
///
/// Public within `src/` (not barrel-exported) so the mirror suite can
/// exercise contour building directly, as the reference does with
/// in-module tests.
final class GlyphPoint {
  const GlyphPoint({required this.x, required this.y, required this.onCurve});

  final int x;
  final int y;
  final bool onCurve;

  @override
  bool operator ==(Object other) =>
      other is GlyphPoint &&
      other.x == x &&
      other.y == y &&
      other.onCurve == onCurve;

  @override
  int get hashCode => Object.hash(x, y, onCurve);

  @override
  String toString() => 'GlyphPoint($x, $y, onCurve: $onCurve)';
}

/// Decoded points plus where each contour ends. The intermediate form shared by
/// the simple and composite paths.
///
/// Public within `src/` for the same reason as [GlyphPoint].
final class GlyphPoints {
  const GlyphPoints({this.points = const [], this.endPts = const []});

  final List<GlyphPoint> points;

  /// Index of the LAST point of each contour, as stored in the font.
  final List<int> endPts;
}

// ─────────────────────────────────────────────────────────────────────────────
// Big-endian reads
// ─────────────────────────────────────────────────────────────────────────────

int _readU16(List<int> buf, int offset) {
  if (offset < 0 || offset + 2 > buf.length) {
    throw const BufferTooShort();
  }
  return (buf[offset] << 8) | buf[offset + 1];
}

int _readI16(List<int> buf, int offset) => _readU16(buf, offset).toSigned(16);

int _readU32(List<int> buf, int offset) {
  if (offset < 0 || offset + 4 > buf.length) {
    throw const BufferTooShort();
  }
  return (buf[offset] << 24) |
      (buf[offset + 1] << 16) |
      (buf[offset + 2] << 8) |
      buf[offset + 3];
}

// ─────────────────────────────────────────────────────────────────────────────
// GlyphParser
// ─────────────────────────────────────────────────────────────────────────────

/// Reads glyph outlines out of a loaded font.
final class GlyphParser {
  GlyphParser._(this._glyf, this._loca, this._locaIsLong, this._numGlyphs);

  final Uint8List _glyf;
  final Uint8List _loca;
  final bool _locaIsLong;
  final int _numGlyphs;

  /// Bind a parser to a font, checking up front that it can work at all.
  ///
  /// Every requirement is verified here rather than on first use, so a CFF
  /// font or a bitmap-only font is rejected at the point the caller can still
  /// do something about it.
  factory GlyphParser.of(font_parser.FontFile font) {
    final glyf = font.table([0x67, 0x6C, 0x79, 0x66]); // "glyf"
    if (glyf == null) throw const UnsupportedFontFormat();
    final loca = font.table([0x6C, 0x6F, 0x63, 0x61]); // "loca"
    if (loca == null) throw const MissingTable('loca');

    // 0 = short (u16, halved), 1 = long (u32). Anything else is nonsense,
    // and guessing would silently produce wrong offsets, so refuse.
    var locaIsLong = false;
    try {
      final format = font.indexToLocFormat();
      if (format == 0) {
        locaIsLong = false;
      } else if (format == 1) {
        locaIsLong = true;
      } else {
        throw const MissingTable('head');
      }
    } on font_parser.FontError {
      throw const MissingTable('head');
    }

    var numGlyphs = 0;
    try {
      numGlyphs = font.numGlyphs();
    } on font_parser.FontError {
      throw const MissingTable('maxp');
    }

    return GlyphParser._(glyf, loca, locaIsLong, numGlyphs);
  }

  /// How many glyphs the font has, from `maxp`.
  int get numGlyphs => _numGlyphs;

  /// The outline for one glyph.
  ///
  /// `null` means the glyph is empty — a space, or any glyph with no
  /// contours. That is an ordinary thing for a font to contain, so it is not
  /// an error; callers draw nothing and carry on.
  GlyphOutline? glyphOutline(int glyphId) {
    // The reference takes a u16, so negatives are unrepresentable
    // there; here they are simply out of range (rather than falling
    // through to a confusing buffer error).
    if (glyphId < 0 || glyphId >= _numGlyphs) {
      throw GlyphIndexOutOfRange(glyphId);
    }

    final glyphData = _glyphData(glyphId);
    if (glyphData == null) return null;

    final bounds = BoundingBox(
      xMin: _readI16(glyphData, 2),
      yMin: _readI16(glyphData, 4),
      xMax: _readI16(glyphData, 6),
      yMax: _readI16(glyphData, 8),
    );

    final budget = Budget();
    final points = _decodePoints(glyphId, 0, budget);

    return GlyphOutline(
      glyphId: glyphId,
      bounds: bounds,
      contours: buildContours(points),
    );
  }

  /// Outlines for several glyphs.
  ///
  /// A convenience for the subsetting case, which asks for a few hundred at
  /// once. Errors are per glyph so one bad glyph does not lose the rest.
  List<GlyphOutlineResult> glyphOutlines(List<int> ids) => [
        for (final id in ids)
          (() {
            try {
              return GlyphOutlineOk(glyphOutline(id));
            } on GlyphError catch (e) {
              return GlyphOutlineErr(e);
            }
          })(),
      ];

  /// The raw bytes of one glyph, or `null` if the glyph is empty.
  ///
  /// ## The `loca` format trap
  ///
  /// Short entries store *half* the offset, because glyphs are 2-byte
  /// aligned and halving lets a `u16` address 128 KiB instead of 64 KiB.
  /// Forgetting the doubling reads real bytes from the wrong place — a
  /// failure that looks like a rendering bug, not a parsing bug.
  ///
  /// Public within `src/` so the oracle mirror can decode to the same
  /// stage the fixture describes (points, not commands).
  Uint8List? glyphData(int glyphId) => _glyphData(glyphId);

  Uint8List? _glyphData(int glyphId) {
    final int start;
    final int end;
    if (_locaIsLong) {
      start = _readU32(_loca, glyphId * 4);
      end = _readU32(_loca, glyphId * 4 + 4);
    } else {
      start = _readU16(_loca, glyphId * 2) * 2;
      end = _readU16(_loca, glyphId * 2 + 2) * 2;
    }

    // Equal offsets mean "no outline". Space is the obvious example, but
    // fonts also use it for unmapped ids in a sparse glyph range.
    if (start >= end) return null;

    // A glyph header alone is 10 bytes; anything shorter is truncated.
    if (start < 0 || end > _glyf.length) throw const BufferTooShort();
    final data = Uint8List.fromList(_glyf.sublist(start, end));
    if (data.length < 10) throw const BufferTooShort();
    return data;
  }

  /// Decode one glyph into points, resolving composites on the way.
  ///
  /// `depth` guards against a font whose glyph references itself.
  ///
  /// Public within `src/` so the oracle mirror can decode to the same
  /// stage the fixture describes.
  GlyphPoints decodePoints(int glyphId, int depth, Budget budget) =>
      _decodePoints(glyphId, depth, budget);

  GlyphPoints _decodePoints(int glyphId, int depth, Budget budget) {
    if (depth > maxCompositeDepth) {
      throw const CompositeDepthExceeded();
    }

    final data = _glyphData(glyphId);
    if (data == null) return const GlyphPoints();

    final numberOfContours = _readI16(data, 0);
    if (numberOfContours >= 0) {
      return parseSimpleGlyph(data, numberOfContours);
    } else {
      return _parseCompositeGlyph(data, depth, budget);
    }
  }

  /// Resolve a composite into the flattened points of its components.
  ///
  /// Each record names a component glyph, how to place it, and whether
  /// another record follows. We decode the component (recursively — a
  /// component may itself be composite), transform its points, and append.
  GlyphPoints _parseCompositeGlyph(Uint8List data, int depth, Budget budget) {
    // Flag bits. Named rather than inlined because `flags & 0x0008` at the
    // use site is exactly how a reader ends up testing the wrong bit.
    const arg1And2AreWords = 0x0001;
    const argsAreXyValues = 0x0002;
    const weHaveAScale = 0x0008;
    const moreComponents = 0x0020;
    const weHaveAnXAndYScale = 0x0040;
    const weHaveATwoByTwo = 0x0080;

    final points = <GlyphPoint>[];
    final endPts = <int>[];
    var offset = 10; // past the glyph header

    while (true) {
      final flags = _readU16(data, offset);
      final componentId = _readU16(data, offset + 2);
      offset += 4;

      // The two arguments are either byte- or word-sized, and mean
      // either an offset or a pair of point indices.
      final int arg1;
      final int arg2;
      if (flags & arg1And2AreWords != 0) {
        arg1 = _readI16(data, offset);
        arg2 = _readI16(data, offset + 2);
        offset += 4;
      } else {
        if (offset < 0 || offset + 2 > data.length) {
          throw const MalformedComposite();
        }
        final b0 = data[offset];
        final b1 = data[offset + 1];
        offset += 2;
        // Point indices are UNSIGNED bytes; offsets are SIGNED. Reading
        // an anchor index as signed would make index 200 mean -56.
        if (flags & argsAreXyValues != 0) {
          arg1 = b0.toSigned(8);
          arg2 = b1.toSigned(8);
        } else {
          arg1 = b0;
          arg2 = b1;
        }
      }

      // The 2x2 part of the transform, in F2Dot14: a signed 16-bit value
      // holding a number in [-2, 2) with 14 fractional bits.
      final double a, b, c, d;
      if (flags & weHaveAScale != 0) {
        final scale = f2dot14(_readI16(data, offset));
        offset += 2;
        a = scale;
        b = 0.0;
        c = 0.0;
        d = scale;
      } else if (flags & weHaveAnXAndYScale != 0) {
        final x = f2dot14(_readI16(data, offset));
        final y = f2dot14(_readI16(data, offset + 2));
        offset += 4;
        a = x;
        b = 0.0;
        c = 0.0;
        d = y;
      } else if (flags & weHaveATwoByTwo != 0) {
        a = f2dot14(_readI16(data, offset));
        b = f2dot14(_readI16(data, offset + 2));
        c = f2dot14(_readI16(data, offset + 4));
        d = f2dot14(_readI16(data, offset + 6));
        offset += 8;
      } else {
        a = 1.0;
        b = 0.0;
        c = 0.0;
        d = 1.0;
      }

      // Charged before descending, so a wide tree exhausts the budget
      // rather than the stack or the clock.
      budget.chargeComponent();
      final component = _decodePoints(componentId, depth + 1, budget);

      // Placement. The common case is an explicit offset; the rare case
      // aligns a point of what we have so far with a point of the
      // component, which is why it has to happen after decoding it.
      final int dx;
      final int dy;
      if (flags & argsAreXyValues != 0) {
        dx = arg1;
        dy = arg2;
      } else {
        // Anchor indices address the point arrays; anything out of
        // range (including a negative word-sized index, which Rust's
        // `as usize` casts into a huge miss) is a truncated record.
        if (arg1 < 0 ||
            arg1 >= points.length ||
            arg2 < 0 ||
            arg2 >= component.points.length) {
          throw const MalformedComposite();
        }
        final parent = points[arg1];
        final child = component.points[arg2];
        // The transform applies to the child point too, since it is the
        // transformed child that must land on the parent's point.
        final t = transform(child.x, child.y, a, b, c, d);
        dx = parent.x - t.$1;
        dy = parent.y - t.$2;
      }

      // Points cap: charged against the tree-wide budget before
      // appending, so a hostile fan-out is refused rather than
      // allocated. Ends share the budget: a degenerate simple glyph
      // can otherwise fan out tens of thousands of contour ends per
      // point the same way points fan out.
      budget.chargePoints(component.points.length + component.endPts.length);
      final base = points.length & 0xFFFF;
      for (final point in component.points) {
        final t = transform(point.x, point.y, a, b, c, d);
        points.add(GlyphPoint(
          x: t.$1 + dx,
          y: t.$2 + dy,
          onCurve: point.onCurve,
        ));
      }
      // Contour ends are indices into the point array, so appending a
      // component shifts all of its ends by however many points came
      // before it.
      for (final end in component.endPts) {
        final sum = end + base;
        endPts.add(sum > 0xFFFF ? 0xFFFF : sum);
      }

      if (flags & moreComponents == 0) break;
    }

    return GlyphPoints(points: points, endPts: endPts);
  }
}

/// The shared budgets across one glyph's whole composite tree: at
/// most [maxCompositeComponents] component resolutions and
/// [maxTotalPoints] accumulated points-or-ends in total.
///
/// Threaded through the recursion (rather than checked per frame)
/// so ten nested levels cannot each hold a cap-sized sibling prefix
/// while descending. Fresh per top-level glyph, like the
/// reference's budget.
///
/// Public within `src/` so the oracle mirror can decode exactly as
/// [GlyphParser.glyphOutline] does.
final class Budget {
  Budget()
      : componentsRemaining = maxCompositeComponents,
        pointsRemaining = maxTotalPoints;

  int componentsRemaining;
  int pointsRemaining;

  void chargeComponent() {
    if (componentsRemaining <= 0) throw const CompositeBudgetExceeded();
    componentsRemaining -= 1;
  }

  void chargePoints(int count) {
    if (count > pointsRemaining) throw const CompositePointsExceeded();
    pointsRemaining -= count;
  }
}

// Budget is spelled `Budget` in private signatures above via this alias so
// the public `decodePoints` mirror hook keeps the reference's shape while
// the type itself stays usable from tests.

/// F2Dot14 → double. A signed 16-bit fixed-point value with 14 fractional bits.
///
/// Public within `src/` (not barrel-exported) so the mirror suite can
/// exercise it directly, as the reference does with in-module tests.
double f2dot14(int raw) => raw.toDouble() / 16384.0;

/// Apply the 2x2 part of a component transform.
///
/// A scale turns integer coordinates into fractional ones (150 x 0.25 = 37.5),
/// so how the halves are rounded is part of the format's meaning, not a detail.
///
/// The rule is `floor(x + 0.5)` — round half UP — which is what OpenType
/// consumers use (`otRound` in fontTools). Dart's `double.round()` rounds half
/// *away from zero* instead, so the two agree on +37.5 and disagree on -37.5,
/// giving -37 and -38. A composite scaled onto negative coordinates is exactly
/// where that shows up, and the `halved` glyph in the synthetic fixture exists
/// to keep this pinned.
(int, int) transform(int x, int y, double a, double b, double c, double d) => (
      roundHalfUp(a * x.toDouble() + c * y.toDouble()),
      roundHalfUp(b * x.toDouble() + d * y.toDouble()),
    );

int roundHalfUp(double value) {
  // Matches Rust's `(value + 0.5).floor() as i32`, whose `as` cast
  // saturates; Dart's `floor()`/`toInt()` would throw on overflow
  // instead, so clamp first (all real inputs are small; this only
  // matters for hostile ones).
  final shifted = value + 0.5;
  if (shifted.isNaN) return 0;
  if (shifted >= 2147483648.0) return 0x7FFFFFFF;
  if (shifted < -2147483648.0) return -0x80000000;
  return shifted.floor();
}

// ─────────────────────────────────────────────────────────────────────────────
// Simple glyphs
// ─────────────────────────────────────────────────────────────────────────────

/// Decode a simple (non-composite) glyph's points.
///
/// The body after the 10-byte header is five variable-length arrays, and each
/// one's length depends on the one before it:
///
/// ```text
///   endPtsOfContours[numberOfContours]   u16 each
///   instructionLength                    u16
///   instructions[instructionLength]      u8  each   (hinting; we skip it)
///   flags[numPoints]                     RUN-LENGTH ENCODED
///   xCoordinates[]                       1 or 2 bytes each, PER FLAG
///   yCoordinates[]                       1 or 2 bytes each, PER FLAG
/// ```
///
/// `numPoints` is not stored anywhere: it is `endPtsOfContours.last() + 1`.
/// And the coordinate arrays have no length of their own — you only know how
/// many bytes `xCoordinates` occupies by having decoded every flag first. Get
/// one flag wrong and every coordinate after it is read from the wrong offset,
/// which is why this is verified against an independent implementation.
///
/// Public within `src/` for the same reason as [f2dot14].
GlyphPoints parseSimpleGlyph(List<int> data, int numberOfContours) {
  const onCurvePoint = 0x01;
  const xShortVector = 0x02;
  const yShortVector = 0x04;
  const repeatFlag = 0x08;
  // These two bits do double duty. With the matching SHORT bit set they mean
  // "this one-byte delta is positive"; without it they mean "this coordinate
  // is unchanged from the previous point, and occupies no bytes at all".
  const xIsSameOrPositive = 0x10;
  const yIsSameOrPositive = 0x20;

  if (numberOfContours == 0) return const GlyphPoints();

  var offset = 10;
  final endPts = <int>[];
  for (var i = 0; i < numberOfContours; i++) {
    endPts.add(_readU16(data, offset));
    offset += 2;
  }

  // The point count comes from the last contour's end index. Contour ends
  // must be non-decreasing; if they are not, the glyph is malformed and any
  // count we derive is meaningless.
  final numPoints = endPts.last + 1;
  for (var i = 0; i + 1 < endPts.length; i++) {
    if (endPts[i] > endPts[i + 1]) throw const MalformedContour();
  }

  final instructionLength = _readU16(data, offset);
  offset += 2 + instructionLength; // hinting bytecode: not our concern

  // ── flags, run-length decoded ────────────────────────────────────────────
  //
  // A flag with REPEAT_FLAG set is followed by a count byte saying how many
  // ADDITIONAL points share it. So `[0x37, 0x03]` means four points, not two.
  final flags = <int>[];
  while (flags.length < numPoints) {
    if (offset < 0 || offset >= data.length) {
      throw const BufferTooShort();
    }
    final flag = data[offset];
    offset += 1;
    flags.add(flag);

    if (flag & repeatFlag != 0) {
      if (offset < 0 || offset >= data.length) {
        throw const BufferTooShort();
      }
      final repeat = data[offset];
      offset += 1;
      for (var i = 0; i < repeat; i++) {
        if (flags.length >= numPoints) {
          // A run that would overrun the point count means the flag
          // array and endPtsOfContours disagree about this glyph.
          throw const InvalidFlagRun();
        }
        flags.add(flag);
      }
    }
  }

  // ── coordinates, as deltas from the previous point ───────────────────────
  //
  // Both arrays are stored the same way and X comes first in its entirety,
  // so Y cannot be read until every X has been consumed.
  final xs = <int>[];
  var accumulator = 0;
  final cursor = Cursor(offset);
  for (final flag in flags) {
    accumulator += readDelta(
      data,
      cursor,
      flag & xShortVector != 0,
      flag & xIsSameOrPositive != 0,
    );
    xs.add(accumulator);
  }

  final ys = <int>[];
  accumulator = 0;
  for (final flag in flags) {
    accumulator += readDelta(
      data,
      cursor,
      flag & yShortVector != 0,
      flag & yIsSameOrPositive != 0,
    );
    ys.add(accumulator);
  }

  return GlyphPoints(
    points: [
      for (var i = 0; i < numPoints; i++)
        GlyphPoint(
          x: xs[i],
          y: ys[i],
          onCurve: flags[i] & onCurvePoint != 0,
        ),
    ],
    endPts: endPts,
  );
}

/// A mutable read cursor into a glyph's bytes.
///
/// Public within `src/` so the `readDelta` mirror can observe offset
/// movement exactly as the reference's `&mut usize` does.
final class Cursor {
  Cursor(this.offset);

  int offset;
}

// Cursor is spelled `Cursor` in private signatures above via this alias.

/// Read one coordinate delta, whose width and sign live in the flags.
///
/// | short | same/positive | meaning                          | bytes |
/// |-------|---------------|----------------------------------|-------|
/// | yes   | yes           | +u8                              | 1     |
/// | yes   | no            | -u8                              | 1     |
/// | no    | yes           | delta is ZERO, same as previous  | 0     |
/// | no    | no            | i16                              | 2     |
///
/// The third row is the one that catches people: the bit means "positive" only
/// when the short bit is set. Alone it means the coordinate repeats and
/// consumes no bytes, so treating it as a value desynchronises everything that
/// follows.
///
/// Public within `src/` for the same reason as [f2dot14].
int readDelta(
    List<int> data, Cursor cursor, bool isShort, bool sameOrPositive) {
  if (isShort) {
    if (cursor.offset < 0 || cursor.offset >= data.length) {
      throw const BufferTooShort();
    }
    final magnitude = data[cursor.offset];
    cursor.offset += 1;
    return sameOrPositive ? magnitude : -magnitude;
  } else if (sameOrPositive) {
    return 0;
  } else {
    final delta = _readI16(data, cursor.offset);
    cursor.offset += 2;
    return delta;
  }
}

// ─────────────────────────────────────────────────────────────────────────────
// Points → drawing commands
// ─────────────────────────────────────────────────────────────────────────────

/// Turn decoded points into closed contours of drawing commands.
///
/// This is where the implied on-curve midpoints get restored. Walking one
/// contour, for each point:
///
/// * **on-curve**, previous was on-curve → [LineTo]
/// * **on-curve**, previous was a control point → [QuadTo] ending here
/// * **off-curve**, previous was off-curve → the midpoint between them is an
///   implied on-curve point, so emit [QuadTo] to it and keep the new control
///
/// A contour may also *begin* off-curve, in which case the start point is the
/// midpoint between the first and last points — or, if every point is
/// off-curve (a circle drawn with four control points, which real fonts do
/// contain), the midpoint of the first and last.
///
/// Public within `src/` for the same reason as [f2dot14].
List<Contour> buildContours(GlyphPoints points) {
  final contours = <Contour>[];
  var start = 0;

  for (final end in points.endPts) {
    if (end >= points.points.length || end < start) {
      throw const MalformedContour();
    }
    final slice = points.points.sublist(start, end + 1);
    start = end + 1;

    if (slice.isEmpty) continue;
    contours.add(_buildContour(slice));
  }

  return contours;
}

(int, int) _midpoint(GlyphPoint a, GlyphPoint b) {
  // Integer division truncates toward zero; TrueType's implied point is the
  // arithmetic mean, so use a floor-consistent halving of the sum (Rust's
  // `div_euclid(2)`; Dart's `~/` would round the wrong way for negative
  // odd sums).
  int halved(int s) => s >= 0 ? s ~/ 2 : -((-s + 1) ~/ 2);
  return (halved(a.x + b.x), halved(a.y + b.y));
}

Contour _buildContour(List<GlyphPoint> slice) {
  final commands = <GlyphCommand>[];

  // Where does the pen start? Normally the first on-curve point. If the
  // contour begins off-curve, the true start is implied.
  final int startX;
  final int startY;
  final int firstIndex;
  if (slice[0].onCurve) {
    startX = slice[0].x;
    startY = slice[0].y;
    firstIndex = 1;
  } else if (slice.last.onCurve) {
    startX = slice.last.x;
    startY = slice.last.y;
    firstIndex = 0;
  } else {
    final m = _midpoint(slice[0], slice[slice.length - 1]);
    startX = m.$1;
    startY = m.$2;
    firstIndex = 0;
  }

  commands.add(MoveTo(startX.toSigned(16), startY.toSigned(16)));

  // The pending control point, if the previous point was off-curve.
  (int, int)? control;

  // Walk the contour once, then close back to the start.
  final count = slice.length;
  for (var step = 0; step < count; step++) {
    final index = (firstIndex + step) % count;
    // Stop before re-consuming the point we started on.
    if (step >= count - firstIndex && firstIndex == 1) break;
    final point = slice[index];

    final pending = control;
    if (point.onCurve) {
      if (pending == null) {
        commands.add(LineTo(point.x.toSigned(16), point.y.toSigned(16)));
      } else {
        commands.add(QuadTo(
          pending.$1.toSigned(16),
          pending.$2.toSigned(16),
          point.x.toSigned(16),
          point.y.toSigned(16),
        ));
        control = null;
      }
    } else if (pending == null) {
      control = (point.x, point.y);
    } else {
      // Two controls in a row: the on-curve point between them was
      // omitted by the font and has to be put back.
      final m = _midpoint(
        GlyphPoint(x: pending.$1, y: pending.$2, onCurve: false),
        point,
      );
      commands.add(QuadTo(
        pending.$1.toSigned(16),
        pending.$2.toSigned(16),
        m.$1.toSigned(16),
        m.$2.toSigned(16),
      ));
      control = (point.x, point.y);
    }
  }

  // Close the loop back to where the pen started.
  final pending = control;
  if (pending != null) {
    commands.add(QuadTo(
      pending.$1.toSigned(16),
      pending.$2.toSigned(16),
      startX.toSigned(16),
      startY.toSigned(16),
    ));
  }

  return Contour(commands);
}
