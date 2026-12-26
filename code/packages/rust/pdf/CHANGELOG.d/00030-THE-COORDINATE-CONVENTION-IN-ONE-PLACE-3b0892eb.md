### The coordinate convention, in one place

PDF's origin is bottom-left with y upward; box trees and SVG put it top-left
with y downward. `Content::top_down(page_height)` reconciles them, and the
conversion lives in exactly one function so a sign error fails every rendering
test at once rather than whichever call sites nobody tested.

The flip is deliberately **not** a `cm` matrix: `1 0 0 -1 0 h cm` puts text in
the right place and renders every glyph mirrored. Converting points instead
leaves the text matrix upright. `Page::with_content` also rejects a stream
mirrored about a different height than the page it is placed on, which would
otherwise offset everything silently.

