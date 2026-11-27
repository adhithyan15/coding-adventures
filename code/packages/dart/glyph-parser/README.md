# coding_adventures_glyph_parser (Dart)

TrueType glyph outline parser (`glyf`/`loca`). The Dart lane of the
Rust `glyph-parser` crate.

```dart
import 'package:coding_adventures_font_parser/font_parser.dart' as font_parser;
import 'package:coding_adventures_glyph_parser/glyph_parser.dart';

final font = font_parser.load(bytes);
final parser = GlyphParser.of(font);
final outline = parser.glyphOutline(36); // null when empty
```

## API

- `GlyphParser.of(font)` binds a parser, rejecting CFF fonts and
  fonts missing `loca`/`head`/`maxp` up front.
- `glyphOutline(id)` returns the flattened `GlyphOutline`, `null`
  when the glyph is empty, and throws [GlyphError] when the id is
  out of range or the bytes are malformed.
- `glyphOutlines(ids)` decodes several glyphs with per-glyph
  errors (`GlyphOutlineOk` / `GlyphOutlineErr`).
- Outlines are `Contour`s of `MoveTo` / `LineTo` / `QuadTo`
  commands in font design units; `BoundingBox` is copied from the
  glyph header.
- `maxCompositeDepth` (10) and `maxCompositeComponents` (4096)
  bound hostile composite trees by height and total width.
  `maxTotalPoints` (1,000,000) additionally bounds total decoded
  points (`CompositePointsExceeded`); see below.

## Deliberate divergences from the reference

- Failures throw instead of returning `Result`: [GlyphError] is a
  sealed `Exception` hierarchy whose messages are byte-identical to
  the reference `Display` texts, and `glyphOutline` returns a
  nullable outline.
- Rust's wrapping `as` casts are spelled explicitly (`toSigned`,
  saturation in `roundHalfUp`, floor-consistent halving for implied
  midpoints since Dart's `~/` truncates toward zero).
- Test-only internals (`GlyphPoint`, `GlyphPoints`, `f2dot14`,
  `readDelta`, `buildContours`, `Budget`, `Cursor`) are public
  within `src/` but not barrel-exported, mirroring the reference's
  in-module tests.
- Security hardening beyond the reference: the component budget
  bounds how many components resolve, but one simple glyph can
  hold 65,536 points, so 4,096 of those would allocate ~268M
  points from a sub-megabyte font. `maxTotalPoints` refuses such
  fan-outs before allocating; real fonts peak near 200 points, so
  it only ever fires on hostile input.
