## Unreleased copy budget and attribute merges

### Fixed

- Bound the attribute bytes copied by formatting reconstruction and the
  adoption agency. Past the budget a `tree-builder-copy-limit` diagnostic is
  raised once.
- Attributes from repeated `<html>` and `<body>` tags are merged using a set of
  names rather than by scanning the attribute list once per attribute.

### Added

- `TreeBuilderLimits::max_copy_bytes` (default 8 MiB),
  `DEFAULT_MAX_COPY_BYTES` and `TreeBuilder::set_max_copy_bytes`.

### Changed

- **Breaking:** `TreeBuilderLimits` has a new field.
