## Unreleased — layer and clip ids are checked

### Fixed

Found in the REPO01 1b security reviews (rounds 1 and 2). This behaviour
predates the 1b work.

- **Layer, clip and gradient ids could inject or collide.** These ids are
  written into `<defs>` and referenced as `url(#...)`, where XML escaping is
  not enough.
  - An id such as `a) url(https://example.com/f.svg#x` produced well-formed
    XML that added a second, external filter.
  - An id of `a) ` broke the clip, so its content drew unclipped.
  - Such ids must now start with a letter or `_` and contain only letters,
    digits, `_`, `.` and `-`. Anything else throws a `RangeError` naming
    `layer.id`, `clip.id` or `gradient.id`.
- **Two definitions with one id no longer reach the output.** Previously,
  `url(#id)` resolved to whichever came first: a gradient named `clip-0`
  replaced the first anonymous clip, and two clips named `host` shared one
  region.
  - An explicit id that is already taken in the same SVG is refused.
  - A generated id (`clip-0`, `filter-1`, ...) skips to the next free
    number. With no collision, output is unchanged.
- **Every handler charges its instruction's own size to the render budget**
  (`vm.charge`): a path's commands, a text run's length, a gradient's stops,
  a layer's filters, and so on. Before this, a path of 1000 shared commands
  under 19 shared groups ran out of memory before any refusal. It is now
  refused with `SceneTooLargeError` in well under a second.
- **Corrected the comment and README** that claimed inlined SVGs never
  collide. Generated ids restart in every render.

### Verified

- **Reference property.** Over 6,000 scenes, half of them aimed at this
  check, every `filter` and `clip-path` attribute is exactly one `url(#id)`.
  It resolves, in document order, to a `<filter>` or `<clipPath>`, and to the
  only definition with that id. Over 1,500 references were checked.
- **Targeted cases.** Each injection, collision and duplicate id is refused
  by name. Well-formed ids render unchanged.
- **Size charges.**
  - Shared paths and large text under shared groups are refused.
  - The same instructions without sharing render normally.
- **Negative controls** each fail their tests:
  - disabling the id-shape check;
  - dropping a clip's id claim;
  - dropping the generated-id skip.
- 125 tests; 100% lines, 99.15% branches. All 1,181 book figures are
  byte-identical.

