- **Breaking:** 0.2.0: `layout_itf` takes a trailing `label_shaper:
  Option<&dyn LabelShaper>`; pass `None` for bars only (UI97 brick 24).
  A human-readable label over 4096 characters is refused, even for bars only.
