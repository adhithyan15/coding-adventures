## Unreleased

### Changed
- `HtmlAuthorStylesheet::parse` uses CSS error recovery: an unsupported
  declaration, rule or at-rule is dropped alone instead of refusing the sheet
  (#23270). Only the size limits are errors. New `dropped()` counts what was
  left out.
