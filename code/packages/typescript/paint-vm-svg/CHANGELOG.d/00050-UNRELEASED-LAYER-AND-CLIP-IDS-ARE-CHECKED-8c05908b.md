## Unreleased — layer and clip ids are checked

### Fixed

- A filtered layer's or a clip's id is spliced into `url(#filter-<id>)` or
  `url(#clip-<id>)`, where XML escaping is not enough. An id such as
  `a) url(https://example.com/f.svg#x` produced well-formed XML that added a
  second, external filter, and `a) ` broke the clip so content drew
  unclipped. An explicit id of `1` also collided with the generated id of the
  second anonymous layer. Such ids must now start with a letter or `_` and
  contain only letters, digits, `_`, `.` and `-`; anything else throws a
  `RangeError` naming `layer.id` or `clip.id`. Generated ids start with a
  digit, so the two can no longer collide. This predates the 1b work and was
  found in its security review.
- Corrected a comment and the README: generated ids restart in every render,
  so two SVGs that use filters or clips collide when inlined into one HTML
  page. The comment had said they could not collide.

### Verified

- Over 6,000 scenes, 3,000 of them aimed at this check, every `filter` and
  `clip-path` attribute is exactly one `url(#id)` naming an id the SVG
  defines. Over 1,500 references were checked.
- Each injection and collision id is refused by name; well-formed ids render
  unchanged.
- Negative control: with the check disabled, both tests fail.
- 118 tests; 100% lines, 99.05% branches. All 1,181 book figures are
  byte-identical.

