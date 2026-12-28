### Fixed

- Bound the bytes one parse spends copying formatting elements, attributes
  included, for reconstruction, the adoption agency and table foster
  parenting. Past the budget nothing more is copied and one
  `formatting-reconstruction-limit` diagnostic is raised.
- Comparing two pending formatting elements no longer searches one attribute
  list once per attribute of the other.

### Added

- `HtmlParserLimits::max_formatting_copy_bytes` (default 8 MiB) and
  `DEFAULT_MAX_FORMATTING_COPY_BYTES`.

### Changed

- **Breaking:** `HtmlParserLimits` has a new field.
