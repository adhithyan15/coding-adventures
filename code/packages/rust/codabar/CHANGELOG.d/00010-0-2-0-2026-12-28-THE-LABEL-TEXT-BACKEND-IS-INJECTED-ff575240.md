## [0.2.0] - 2026-12-28 — the label text backend is injected

### Changed

- **Breaking:** `layout_codabar` takes a trailing `label_shaper: Option<&dyn LabelShaper>`.
  Pass `None` for bars only. No native text backend is built in (UI97 brick 24).
- A human-readable label over 4096 characters is refused, even for bars only.
