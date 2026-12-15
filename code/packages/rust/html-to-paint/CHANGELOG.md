# Changelog

## Unreleased

- Use the paired native Cairo glyph provider for Linux pixel fixtures.

- Preserve editing mode on generic focus regions and expose their shared
  transformed/clipped containment test for contenteditable pointer routing.

- Emit transformed, clipped generic focus regions and carry sequential-focus
  metadata plus top-layer ancestry on client-side image-map areas.

- Preserve focus keys, document order, `tabindex`, accessible names, and shared
  geometry on link, control, and disclosure hit regions.

- Emit shape-aware, scaled client-side image-map link regions with shared
  transforms, clipping, first-match precedence, and accessibility metadata.

- Preserve effective link targets, download filenames, and opener/referrer
  restrictions in transformed, clipped hit regions.

- Emit transformed, clipped top-layer regions for shared dialog/popover hit
  testing and modal host projection.

- Emit transformed, clipped, scroll-aware details-summary hit regions with
  stable disclosure keys and open state.

- Resolve explicit and implicit labels into semantic control hit regions while
  preserving direct nested-control precedence.

- Emit typed control hit regions with the same transforms, rounded overflow
  clips, fixed positioning, and topmost hit policy as links.

- Compose layout-effect transforms while extracting link regions so paint and
  hit testing share visual geometry; transformed regions use conservative
  axis-aligned bounds.
- Retain transformed elliptical ancestor overflow clips on link regions and
  reject corner hits outside the painted clip.

## 0.6.0

- Exercise computed CSS table geometry and decorated cells through the shared
  HTML-to-layout-to-paint pipeline without introducing host-specific behavior.

## Unreleased

- Bound scene scroll extents to positioned overflow, intersect link regions
  with ancestor clips, and preserve fixed-link viewport hit testing.
- Add composition through a pre-parsed `HtmlStyleContext`, preserving the
  existing theme-only and visited-link entry points as compatibility wrappers.
- Add stable URI discovery and tri-state incremental image resolution so
  pending resources preserve geometry without becoming failure diagnostics.

## 0.5.0

- Add visited-aware HTML composition through a narrow URL-state callback while
  retaining the existing all-unvisited entry point.
- Carry inherited link underlines through layout fragmentation into paint
  rectangles and backend scenes.

## 0.4.0

- Preserved HTML image `alt` text in paint instruction metadata.
- Added tolerant Mosaic image resolution that keeps successful resources,
  replaces failures with clipped bordered alt-text boxes, and reports every
  recoverable failure to the host.
- Added real Cairo acceptance for fetch-failure fallback rasterization.

## 0.3.0

- Added the host-supplied `HtmlImageFetcher` resource boundary.
- Added atomic URI image resolution from fetched GIF or baseline JPEG bytes
  into backend-neutral `ImageSrc::Pixels`.
- Added canned inline-image HTML acceptance through parsing, layout, paint,
  resource resolution, decoding, and Cairo RGBA rasterization.

## 0.2.1

- Added a cross-platform Cairo acceptance test proving canned text-only HTML
  traverses parsing, shared layout, paint-scene emission, and rasterization
  into a non-uniform RGBA pixel buffer.
- Kept URI image decoding outside the raster test so resource loading remains
  an explicit follow-up gate rather than a hidden backend responsibility.

## 0.2.0

- Added `LinkRegion` values in logical document-content coordinates.
- Added iterative `extract_link_regions` traversal with absolute coordinate
  accumulation and invalid/empty box filtering.
- Added `hit_test_link` for viewport coordinates plus vertical scroll offset,
  with half-open right and bottom edges.
- Added extracted link regions to `HtmlPaintOutput`.

## 0.1.0

- Added `html_render_tree_to_paint`, the browser-facing composition of
  `html-to-layout`, `layout-block`, and `layout-to-paint`.
- Added `HtmlPaintViewport` and `HtmlPaintOutput`; the output retains both
  positioned geometry and the backend-neutral paint scene.
- Added canned HTML acceptance coverage for background, text, inline link
  styling, resolved image metadata, and scrollable scene height.
