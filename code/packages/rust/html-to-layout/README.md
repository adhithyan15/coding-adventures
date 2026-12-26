# html-to-layout

`html-to-layout` is the browser-facing front end for the shared Rust layout
stack. It converts the `BrowserRenderTree` produced by `html-parser` into a
`layout-ir::LayoutNode` tree:

```text
HTML source
  -> html-parser
  -> BrowserRenderTree
  -> HtmlStyleContext (UA theme + parsed author sheets)
  -> html-to-layout
  -> LayoutNode
  -> layout-block
  -> PositionedNode
  -> layout-to-paint
```

## API

- `html_render_tree_to_layout(&BrowserRenderTree, &HtmlTheme) -> LayoutNode`
- `html_render_tree_to_layout_with_link_state(..., is_visited) -> LayoutNode`
- `HtmlAuthorStylesheet::parse(source) -> Result<HtmlAuthorStylesheet, HtmlStyleError>`
- `html_render_tree_to_layout_with_style_context(..., context, is_visited) -> LayoutNode`
- `mosaic_html_theme() -> HtmlTheme`

Stylesheets and `style` attributes are untrusted. `parse` returns an error, and
never panics, for text it cannot use; a rejected sheet or attribute is dropped
and the page still renders. Escapes in selectors and property names are decoded,
so `.md\:flex` matches `class="md:flex"`.

The adapter maps parser-supplied display categories, text, headings, images,
hidden content, stable IDs, and resolved link/resource URLs. Browser metadata
needed after layout is retained under `LayoutNode.ext["html"]`, so positioned
nodes still carry link targets and semantic roles for hit testing.
Inline semantic containers also retain margin, padding, border paint, and a
typed `inlineBox` decoration-break extension so shared line layout can build
accurate slice/clone fragments.
Decoded image dimensions and computed `aspect-ratio`/`object-fit` values enter
the producer-neutral `replaced` contract rather than host-specific image code.
Inputs, buttons, textareas, and selects enter the `layout-controls` contract
with stable keys, intrinsic dimensions, computed `appearance`, and current
state. Text-backed controls remain atomic in every formatting context.
The optional visited callback receives only resolved URLs. It selects theme
colors and inherited link decoration without exposing history or persistence
policy to this producer adapter. `HtmlStyleContext` adds a host-neutral
computed-style boundary: grammar-validated author rules resolve type, class,
ID, attribute, descendant/child, structural child, `:link`, and `:visited`
selectors by importance, specificity, and source order. Element `style`
declarations share that cascade, inherited custom properties resolve `var()`
values, and viewport dimensions evaluate screen media without coupling layout
to fetch policy. The property profile covers display, foreground/background,
typography, decoration, fixed and percentage dimensions, `em`/`rem` values,
min/max constraints, `auto` horizontal margins, border/content box sizing,
per-side spacing and borders, text alignment, and white-space flow. Parsed
`@import` metadata remains transport-neutral for browser schedulers.
The visual-effects profile maps uniform border radii, opacity, affine
transforms and origins, filter chains, one box/text shadow, blend modes, and
isolation into the producer-neutral `layout-effects` contract. Syntax remains
at this CSS adapter boundary; shared layout, paint, and hit testing consume
only typed metadata.
Multiple image and linear/radial gradient backgrounds, per-layer position,
size, repeat, origin and clip, four elliptical corner pairs, and per-side
border styles map into producer-neutral layout and paint contracts.
Table display roles and HTML span/section metadata map to a typed table
contract alongside computed layout mode, border model/spacing, caption side,
and cell vertical alignment.
Computed `float` and `clear` values map to the typed `ext["float"]` contract;
HTML and hosts remain unaware of exclusion geometry.

This bridge intentionally keeps CSS syntax in `css-parser`, browser loading in
`venture-browser-core`, and inline geometry in the layout engines. It projects
computed values, preformatted whitespace, and producer metadata into the
shared IR; `layout-block` and `layout-inline` continue to own word
fragmentation, baseline alignment, and semantic wrapper geometry.

## Limits and hostile input

The numbers live in `src/limits.rs` and are specified, with the behaviour at
each of them, in
[`code/specs/html-to-layout.warrant`](../../../specs/html-to-layout.warrant).
The rule follows CSS: an out-of-range number is clamped, a selector or value
that is too complex is invalid (it matches or applies nothing), and a
stylesheet or `style` attribute that is too big is refused.

A stylesheet is otherwise never refused. It is read with CSS error recovery:
a declaration, rule or at-rule the parser does not accept is dropped alone,
`HtmlAuthorStylesheet::dropped` counts them, and the rest of the sheet applies.

| What | Limit | Beyond it |
|---|---|---|
| Stylesheet | 1 MiB, 262144 tokens, 16384 rules | `parse` returns an error |
| Author stylesheets | 256 | the builder errors; extra ones are ignored |
| `style` attribute | 64 KiB | ignored |
| Selector | 128 compounds, 1024 parts | never matches |
| Value | 4096 tokens | declaration dropped |
| `var()` | depth 16, 1024 substitutions | declaration dropped |
| `content` | 256 parts, 64 KiB of text | no generated box |
| Element nesting | 128 | descendants are flattened into one level |
| Custom properties on one element | 128 KiB | the property is unset |
| Text `var()` copies into a value | 128 KiB | declaration dropped |
| Selector matching, whole document | 2^27 units | no further author rules; the root's `ext["html"]` has `styleBudgetExhausted` |
| Image-map area records, whole document | 16384, 4 MiB of text | later areas omitted; that `imageMap` has `areasOmitted` |
| Grid tracks and lines | 1000 | clamped |
| Length, font size, line height | 2^25 px, 10000 px, 1000 | clamped |

Unsupported selectors (`+`, `~`, `:hover`, `:not()` and other unknown
pseudo-classes) match nothing rather than matching as if the unsupported part
were absent. Selectors match elements only; text inherits from its element.

## Verification

From `code/packages/rust`:

```sh
cargo test -p html-to-layout
cargo clippy -p html-to-layout --all-targets -- -D warnings
```

## History and the top layer

`is_visited` may change a colour and nothing else:

- A rule with `:visited` in its selector sets only `color`, the `*-color`
  longhands and the colour inside a `background` shorthand. As in Chromium it
  repaints what the unvisited style already has, at the unvisited opacity: it
  cannot add a background. A value with no readable colour is ignored.
- Matching never asks: it takes every link to be visited and notes which
  links the match stands on, and the rule paints if all of those say yes. Each
  link is asked about once per conversion, when first needed, which is the same
  order for every history.
- Every matched `:visited` rule is resolved, `var()` included, and charged to
  the work budget whether or not it paints. Only where the colour goes differs.
- Shadows drawn in `currentColor` keep the unvisited colour.

A compound that says both `:link` and `:visited` matches nothing.

Open dialogs sit above any `z-index` a page can write.

## Weakness classes

The CWE classes this package declares, each attacked by a `cwe_<id>_` test, are
listed in [`html-to-layout.hardening.json`](../../../specs/html-to-layout.hardening.json).
