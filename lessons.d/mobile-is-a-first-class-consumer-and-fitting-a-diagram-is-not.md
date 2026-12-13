---
category: Repo policy / workflow reminders
---

# Mobile is a first-class consumer and fitting a diagram is not proof that it is readable

Mobile is a required consumer for every page: landing/product/package pages,
documentation, blogs, demos and reports, with or without diagrams. This includes
navigation, tables, code, forms and media. Derive coverage from every built HTML
route, not selected pages or templates; follow
[PF02](../code/specs/PF02-every-page-responsive-acceptance.md). Start with a 320
CSS-pixel viewport and require responsive acceptance before shipping. Desktop
screenshots do not establish mobile support.

The SVG backend emitted intrinsic width and height without a `viewBox`, so CSS
could resize the viewport while leaving fixed scene coordinates clipped. Adding
the matching `viewBox` and preserving aspect ratio fixes coordinate scaling,
but shrinking a wide graph can still turn its labels into unreadable text.

Keep these checks distinct: page containment, complete visible geometry, label
readability and usable navigation. Measure transformed labels in an actual
browser with JavaScript disabled; a source `font-size`, character count, or
string snapshot cannot prove readable output. Include narrow screens, long and
non-Latin labels, zoom/reflow, light/dark themes, keyboard, touch and print.

Prefer measured wrapping and a suitable narrow layout. For diagrams whose
relationships cannot fit readably, use a labelled, focusable local scroll region
with visible instructions, an accessible relationship summary and a static
full-size link. Do not hide page overflow, clip content, or reduce labels to tiny
text to obtain a passing width assertion. This is a scoped density fallback, not
permission to defer responsive design. The diagram contract is
[MD03](../code/specs/MD03-static-responsive-diagrams.md); its implementation work
is tracked in [#21036](https://github.com/adhithyan15/coding-adventures/issues/21036).
