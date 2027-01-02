- **WD-100b: ASCII-only win32 folding and reserved names in `lexical_containment`.**  The win32 flavour folded
  names (and the UNC server and share) with `str::to_lowercase`, which is full Unicode (the Kelvin sign equalled
  `k`); it now uses `to_ascii_lowercase`, so every non-ASCII code point is compared exactly and a non-ASCII case
  variant is "not inside" (fails closed).  A win32 child with a reserved device name (`CON`, `PRN`, `AUX`, `NUL`,
  `COM1`..`COM9`, `LPT1`..`LPT9`, with or without an extension) or a component ending in a dot or space is never
  inside (`refused_component`).  The shared-fixture test now runs 120 cases (43 new) and a new test pins the names,
  look-alikes and the non-ASCII pairs.  `effect_certificate.json` regenerated (only `source_digest` moved; declared
  effects and capabilities unchanged).  `validate_repo_path` (registry paths) already refused these names and is
  unchanged.

