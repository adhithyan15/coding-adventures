## 2026-10-08 (layout containers inherit font weight)

- `Row`, `Column`, and `Stack` parts now pass supported authored
  `font-weight` values to descendant `Text` nodes. The inherited typography
  context does not add the fill anchors reserved for styled table cells, and
  unsupported values remain visible in degradation reports.

