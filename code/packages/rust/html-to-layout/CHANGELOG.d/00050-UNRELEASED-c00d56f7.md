## Unreleased

### Added

- Compute CSS grid container and item values into a typed `ext["grid"]`
  boundary, including track lists, named areas, implicit tracks, placement
  shorthands, spans, gaps, ordering, and two-axis alignment.
- Compute CSS flex container/item longhands and shorthands into the typed,
  layout-engine-independent `flex` extension contract.
- Add context-aware `%`, `em`, and `rem` computation, `auto` sizing/margins,
  min/max constraints, border-box sizing, per-side border values, text
  alignment, and white-space projection into reusable layout and paint seams.
- Add element style declarations, inherited custom properties and `var()`
  resolution, edge shorthands/longhands, attribute and structural selectors,
  viewport-aware media evaluation, and transport-neutral `@import` metadata.
- Add grammar-validated author stylesheets, selector specificity/source-order
  cascade, inherited computed styles, media-independent style contexts, and a
  reusable layout boundary for display, color, backgrounds, typography,
  decoration, dimensions, margin, and padding.

