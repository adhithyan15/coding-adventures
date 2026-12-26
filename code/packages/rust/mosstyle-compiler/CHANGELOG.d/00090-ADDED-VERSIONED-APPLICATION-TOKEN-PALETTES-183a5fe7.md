### Added - versioned application token palettes

- Added strict schema-v1 JSON token-palette parsing with global values and
  optional per-backend overrides.
- Added `compile_with_tokens` and `analyze_with_tokens`; existing entry points
  retain the built-in palette.
- Single-token aliases resolve recursively, while invalid names, unsafe
  declarations, unknown backends, missing aliases, and cycles are rejected.
- Added validated palette layering so dependency, package, and explicit
  application values can establish deterministic precedence.

