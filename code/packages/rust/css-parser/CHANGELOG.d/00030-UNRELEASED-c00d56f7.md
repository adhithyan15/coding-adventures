## Unreleased

### Changed
- **Removed** `create_css_parser` and `parse_css`, which panicked on unlexable
  input (CWE-248, #23118). Use `try_create_css_parser`, then `parse`.

