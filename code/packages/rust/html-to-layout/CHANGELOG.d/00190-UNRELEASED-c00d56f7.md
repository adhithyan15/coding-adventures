## Unreleased

### Security
- Open dialogs and popovers sit above every authored `z-index` (CWE-451).
- A `:visited` rule sets colours only (CWE-200). It repaints only what is
  there, and costs the shared work budget the same whatever the history, so
  running out of budget reveals nothing.
- Matching never asks `is_visited`; the links a match stands on are asked
  about afterwards, once each per conversion, the same questions for every
  history.
- `:visited` values are resolved and charged whether or not they paint, so the
  time and budget they cost are the same for every history.
- Shadows no longer take the theme's visited colour.
- `a:visited:link` matches nothing; it used to style every link.
- A stylesheet parse error no longer quotes the sheet (CWE-209).
- A comment left open at the end of a sheet is dropped; the rules before it
  still apply.

### Added
- `HtmlComputedStyle::visited_color`.
- One `cwe_<id>_` test per declared weakness class, fault injection at every
  `is_visited` call, the BR10 lint sets and `#![forbid(unsafe_code)]`.

### Fixed
- `required_capabilities.json` follows the schema.
