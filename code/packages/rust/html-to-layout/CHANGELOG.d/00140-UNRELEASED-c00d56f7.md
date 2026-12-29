## Unreleased

### Fixed

- `*` (and attribute or class selectors) no longer match text runs, which let a
  universal rule repaint text over its element's more specific rule.
- A comment-only piece of a `style` attribute no longer voids the attribute.

### Tests

- Property tests for cascade order, specificity monotonicity, idempotent
  re-application, agreement of selector matching with a brute-force matcher,
  and arbitrary selector token streams; a seeded fuzz test of stylesheets and
  `style` attributes; boundary tests for every limit.
