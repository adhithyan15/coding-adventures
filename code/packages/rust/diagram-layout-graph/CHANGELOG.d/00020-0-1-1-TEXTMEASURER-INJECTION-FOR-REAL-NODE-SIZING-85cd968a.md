## 0.1.1 — TextMeasurer injection for real node sizing

### Changed
- `layout_graph_diagram` signature: `(diagram, options, measurer: Option<&dyn TextMeasurer>)`.
  Callers on Apple platforms can pass a `NativeMeasurer` from `layout-text-measure-native` for
  accurate CoreText-based node widths. Passing `None` retains the previous `char_width` heuristic.
- `node_width` now accepts `Option<&dyn TextMeasurer>` and delegates to the measurer when present:
  `width = max(min_node_width, h_padding × 2 + measured.width)`. When `None`, falls back to
  `h_padding × 2 + label.len() × char_width` as before.
- Added `label_font_spec()` helper returning the canonical label font (Helvetica 14 pt weight 400)
  used when calling the measurer — matches `diagram-to-paint`'s `label_font` default.
- Added `layout-ir` dependency for `TextMeasurer` and `FontSpec`.

### Tests — 12 pass (unchanged)

All existing tests pass `None` for the measurer and therefore exercise the heuristic path.

