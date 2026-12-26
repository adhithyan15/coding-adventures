### Changed — unknown backends and oversized files are refused; error output is safe

- A `backend` in `[[host_assets.*]]` or `[[host_effects.*]]` must be on a
  closed roster (UI29 §4.2.1). `backend = "reakt"` used to match nothing
  silently; it is now `ManifestError::UnknownBackend`, with the closest
  accepted name. New public constants `BACKENDS` and `ANDROID_BACKEND`.
  `*` stays valid in `host_assets.files` only; in `host_assets.dependencies`
  it matched nothing and is now refused.
- `parse_path` reads at most `MAX_MANIFEST_BYTES` (256 KiB) plus one byte and
  returns `ManifestError::FileTooLarge` past it. It read without limit.
- `Debug` on `ManifestError` is capped at 1024 bytes, like `Display`. Short
  errors print as `derive(Debug)` did.
- Every value an error message quotes is escaped, so a backtick in a value
  cannot write message text. Long values are cut after 214 characters.
- Both forms escape Unicode Cc, Cf, Zl and Zp (bidi overrides, line
  separators, zero-width characters), not only control characters.

Tests: `tests/backend_roster.rs`, `tests/size_limit.rs`,
`tests/error_output.rs`, and unit tests for the bounded reader and the
invisible-character table (every scalar value). No dependency changed.
