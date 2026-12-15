# Changelog

## Unreleased

- Read Cargo graph output separately from download progress on Windows and
  require both graph commands to exit successfully before checking dependencies.

- Compile the Cairo text backend only on Linux so Windows checks of the
  workspace package do not require Linux Cairo or pkg-config. The Windows
  front checks both target dependency graphs and labels Cairo runtime tests
  NOT_RUN instead of presenting an empty crate as runtime coverage.
- Reject empty or NUL-containing decoded font-family bindings before they
  reach Cairo's C string API.

## 0.1.0

- Add a Cairo-backed Linux font resolver and metrics provider.
- Shape printable ASCII LTR text into actual Cairo glyph IDs and clusters.
- Reject text and shaping requests outside the documented first-stage scope.
