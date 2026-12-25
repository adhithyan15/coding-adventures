### Changed — unknown tables and keys are refused, with a suggestion

A misspelled table or key used to be skipped: `[dependancies]` read as "no
dependencies", `licence` beside `license` vanished. The manifest schema is
now closed (UI29 §4.2.1).

- New `ManifestError::UnknownKey`, naming the table and key and suggesting
  the closest valid key within edit distance `max(1, len/3)`. Unknown keys
  that already failed as `TomlSyntax` now report this instead.
- New `ManifestError::NotATable`: `kernel = ["1"]` and positional entries in
  `host_assets`/`host_effects` used to be accepted.
- New `ManifestError::TooDeeplyNested`: brackets past 16 deep are refused
  before parsing. Nesting near 70 overflowed a 1 MiB stack and aborted.
- Error messages are at most 1024 bytes.

The closest-name function is private to this crate until the shared
`mosaic-diagnostics` crate exists. No third-party dependency was added; the
in-repo test bootstrap is a new dev-dependency.

Tests: `tests/unknown_keys.rs`, `tests/closed_schema.rs` (per table, every
single-character edit of every key, faults), `tests/fuzz_parse.rs`.
