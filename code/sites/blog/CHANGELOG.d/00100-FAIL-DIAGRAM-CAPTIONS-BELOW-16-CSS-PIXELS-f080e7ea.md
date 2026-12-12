- The responsive probe now reports diagram figure titles and full-size links below
  16 CSS pixels as blocking `small-text` findings. The existing browser fixture
  covers the diagram-specific threshold without changing the page-wide 12px
  threshold or report schema.
- Responsive audit HTML pages now live under `site/` in the fixture tree, separate
  from generated `dist/` output so their authored bytes are hashed as test inputs.
