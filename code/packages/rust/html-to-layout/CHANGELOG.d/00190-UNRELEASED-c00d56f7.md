## Unreleased

### Security
- Open dialogs and popovers sit above every authored `z-index` (CWE-451).
- A `:visited` rule sets colours only (CWE-200). It repaints only what is
  there, and costs the shared work budget the same whatever the history, so
  running out of budget reveals nothing.
- A stylesheet parse error no longer quotes the sheet (CWE-209).
- A comment left open at the end of a sheet is dropped; the rules before it
  still apply.

### Added
- One `cwe_<id>_` test per declared weakness class, fault injection at every
  `is_visited` call, the BR10 lint sets and `#![forbid(unsafe_code)]`.

### Fixed
- `required_capabilities.json` follows the schema.
