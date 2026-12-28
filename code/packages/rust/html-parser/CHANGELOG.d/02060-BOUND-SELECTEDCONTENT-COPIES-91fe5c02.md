### Fixed

- The contents a selected `<option>` gives to each `<selectedcontent>` are
  charged to the same per-parse copy budget as formatting elements.

### Changed

- The budget field, constant and diagnostic cover every copy, so they are
  `HtmlParserLimits::max_copy_bytes`, `DEFAULT_MAX_COPY_BYTES` and
  `copy-limit`.
