# TXT03e — Cairo Latin text baseline

## Purpose

Venture needs a readable first native text path on Linux so its product
evidence can show an actual historical page passing through Venture's parser,
layout, paint, and Cairo rasterizer. This profile is a deliberately bounded
baseline. It does not claim modern browser text support or replace the planned
TXT03c Pango backend.

TXT03e pairs the TXT00 `FontResolver`, `FontMetrics`, and `TextShaper` traits
with the same Cairo toy font face. It supports printable 7-bit ASCII and
left-to-right shaping only. Cairo maps each ASCII code point to a glyph in the
selected font face, reports each glyph's actual Cairo glyph ID and pen
position, and later `paint-vm-cairo` draws those IDs with that same family,
weight, and slant. The source text remains in the browser document tree and
response; glyph IDs are a paint representation, not a substitute for semantic
text.

## Boundaries

Supported input is printable ASCII (`U+0020` through `U+007E`) with LTR
direction, no script override or `Latn`, no OpenType feature overrides, and
normal font stretch. The resolver preserves the first requested CSS family;
Cairo and the host font configuration choose the physical face. Font size is
provided per shape call and is not part of the font binding.

The backend rejects non-ASCII text, RTL or vertical direction, unsupported
script/feature requests, and non-normal stretch with a typed error. It does
not turn Unicode code points into pretend glyph IDs. It does not perform
kerning, ligature, bidi, complex-script shaping, or font fallback segmentation.
The browser's layout path must not describe this as full proportional-font or
international-text support.

`CairoHandle` carries the requested family and resolved weight/slant selection.
`font_ref` records that same selection in a `cairo:` binding. The Cairo paint
adapter must parse the binding and select the matching family, weight, and
slant before `show_glyphs`. A binding that cannot be parsed or a non-Cairo
binding presented to this adapter is not reinterpreted as another glyph
domain.

Metrics use a synthetic 1000-unit em and Cairo font extents measured at 1000
pixels. The layout scale then converts the returned design-like values to the
requested CSS size. Ascent, descent, line gap, cap height, and x-height come
from Cairo metrics/text extents; underline metrics are unavailable and return
`None`. Measurement and shaping must use identical family/weight/slant
selection.

## Historical page capture

The first Venture capability artifact uses a pinned 2,217-byte ASCII-compatible
response body from the 2013 Internet Archive replay of
`http://info.cern.ch/hypertext/WWW/TheProject.html`, titled “The World Wide Web
project.” The checked-in snapshot is served through an injected
`BrowserResourceFetcher` under that original URL, then loaded by
`venture-browser-core` and the production `venture-browser-cairo` bridge. The
capture is page content only; it does not depict the Mosaic chrome. The live
CERN endpoint was not used in the capture.

The capture command writes an 800×600 initial page viewport. The production
test also resizes to 800×360, scrolls to the bottom and verifies changed pixels;
that shorter scroll-validation frame is test evidence, not the published image.
A generated manifest records the source URL and archive replay, response status,
title, viewport, link count, source digest, PNG digest, OS and Cairo versions,
requested font recipe, Fontconfig face diagnostics and their digests, and
explicit limitations. Cairo's toy-font API does not attest the selected
physical file, so the Fontconfig mapping is diagnostic only. Repeating a frame
in the same host session with the same source and font recipe must yield
identical pixels. This does not promise identical bytes across platforms or
Fontconfig installations.

The acceptance scope is this archived ASCII document's visible text, heading,
links, definition-list layout, and scrollable page surface. The output is
evidence for that tested slice only. The page parser may retain unsupported
content, and no claim is made about all historical HTML, HTTPS, images,
JavaScript, general sites, accessibility APIs, or a complete browser window.

## Verification

The backend tests must check real Cairo font extents, actual glyph IDs from
`cairo_scaled_font_text_to_glyphs`, clusters and advances, font binding round
trips, matching weight/slant at paint time, visible Cairo output, and explicit
rejection of unsupported text/directions/features. Negative tests must prove
that a font-ref from another backend is not silently accepted as Cairo.

The page capture test uses the checked-in archived response, verifies its
length, title, expected visible text and link regions, loads it through
Venture's real browser page pipeline, checks that inline source whitespace
survives into link geometry, asserts a non-empty scroll range after viewport
resize, verifies visible text/link paint, and compares repeated frames in the
same host session pixel-for-pixel. The capture script records source and output
SHA-256 digests. Product image caption and alt text state the URL, host/font
scope, viewport and page-only frame without claiming browser parity.
