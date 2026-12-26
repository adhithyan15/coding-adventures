## Unreleased

### Security
- Open dialogs and popovers sit above every authored `z-index` (CWE-451).
- A `:visited` rule sets colours only (CWE-200).
- A stylesheet parse error no longer quotes the sheet (CWE-209).

### Added
- One `cwe_<id>_` test per declared weakness class, fault injection at every
  `is_visited` call, the BR10 lint sets and `#![forbid(unsafe_code)]`.

### Fixed
- `required_capabilities.json` follows the schema.
