### Fixed — an error holds a bounded amount of a package's text, and prints it escaped (#22354)

Errors are built from what a package supplies: its export list, its
compiler's messages, its manifest, the names of its files. Each was
copied in whole and printed raw.

- **Export lists (MEDIUM, CWE-770).** `ComponentNotExported` copied the
  package's whole export list into every error and every cached failure.
  30,000 exports and 1,000 unexported names reached 1.8 GB and a 28.9 MB
  message. It now keeps the first `MAX_LISTED_EXPORTS` (8) names, each
  cut to 128 bytes, plus `exported`, the count. **API:** the variant
  gains the `exported` field; code that matches it without `..` must add
  it. A short list prints as before; a long one prints as
  `20001 exports, the first 8: [...]`.
- **Details (MEDIUM, CWE-770).** Compiler output (`NestedCompileError`),
  manifest and requirement errors (`ManifestParseError`) and I/O details
  are cut to `MAX_ERROR_DETAIL_BYTES` (4 KiB) where the error is built,
  ending `… (N bytes omitted)`. 3,000 duplicate slots made a 220 KB detail.
- **Escaping (LOW, CWE-150).** Paths, details and quoted expressions are
  printed with control and bidi characters as `\u{…}`. A package
  directory or symlink target named `x<ESC>[2J<LF>FAKE: build ok<U+202E>`
  could clear a terminal, forge a log line or reverse text; it now prints
  as `x\u{1b}[2J\u{a}FAKE: build ok\u{202e}`. This covers every
  `LayoutResolveError`, `VersionMismatch`, `UndeclaredPackageReference`
  and the build-time `ResolveError`.

Tests: `tests/error_bounds.rs` (CWE-770, CWE-150): the review's export
list, a long export name, a 220 KB compile error and a 200 KB requirement
(each must show the omission marker, so the cap really applied), and
hostile names through every error that prints a path or expression.

Mutants: 30, 26 killed, one per cap and per print site. The four
survivors are equivalent: the compiler detail is already `{:?}`-escaped,
a cached manifest failure on the search path is never printed, and two
details hold only an OS path, which `PATH_MAX` bounds. The first run
left 11 alive; the tests for the exact cap boundary, the build-time
`ResolveError`, the `.mll` compile site, the search detail and a
requirement holding ESC were added for them.
