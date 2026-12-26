- **`Path` lowers to SVG (UI39, #14686).** `circle`, `line` and `curve` emit the same inert SVG overlay as the html emitter, with paint from the part's style (`background` → fill, `border-color` → stroke, `border-width` → stroke width). Before this, `Path` fell through to `UnknownPrimitive`, so SpiceWorkbench could not compile on Web Components, and MosaicBook carried a waiver for it.
  - A bound coordinate, from a slot or an expression such as `( segment[0] )`, is interpolated through `Number(...)`, so it can only ever produce a number in the attribute.
  - Paint values go through `escape_html_attribute`, which also guards the template literal.
  - `arc`, an unknown kind, a missing or non-finite coordinate and an unsafe slot name are refused, as on html.
  - `css_value` and `css_declarations` (quote- and paren-aware, #15221) are ported from the html emitter.
  - The MosaicBook waiver is removed: `--check` passes with 3 recorded degradations instead of 4.

