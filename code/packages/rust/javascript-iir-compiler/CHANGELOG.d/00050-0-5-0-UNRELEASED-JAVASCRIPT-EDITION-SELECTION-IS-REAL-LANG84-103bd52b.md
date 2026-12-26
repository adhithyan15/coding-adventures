## 0.5.0 - Unreleased - JavaScript edition selection is real (LANG84 6d)

### Fixed (6d security review)

- A numeric spelling no edition accepts is refused as
  `SyntaxError: Invalid numeric literal '…'` (category Parse) instead of being
  given a value: a misplaced `_` (`1__0`, `0_17`, `1_.5`) or a legacy octal
  with a fraction or exponent (`017.5`, `017e1`). Before, es2021+ printed
  `console.log(0_17)` as 15 and `1__0` as 10.
- Error categories come only from producer text (a fixed message or prefix;
  the parser's depth phrase only inside its expected-list). Source that quotes
  `"spine limit"` is a Parse error, not a Budget refusal.
- An unknown release request is escaped first and then bounded, whole escapes
  only: at most 64 bytes plus `...`.
- Corpus: `trailing_dot_and_legacy`, `numeric_separators_radix` and 10
  separator / legacy-octal rejects, each checked against node v22.

### Added

- `compile_source_at(source, release, module_name)`: lex, parse and compile
  against exactly one ECMAScript edition, chosen by its inventory ID in
  `code/grammars/ecmascript/releases.csv` (`"es2016"` … `"es2025"`). The
  module records the edition in `IIRModule::release`.
- `run_source_at`, `run_module`, `supported_releases`, `resolve_release`,
  `DEFAULT_RELEASE` (`es2020`, the edition the IIR path always used) and
  `SUBSET` (`es-number-log`).
- `FrontendError`: the LANG84 C6 categories (`UnknownRelease`,
  `ReleaseNotAvailable`, `Budget`, `Lex`, `Parse`, `Unsupported`), each
  naming its edition. `message()` returns the producer's text verbatim.
- `profiles` module with one profile, `ecmascript`: the subset has no
  edition-varying semantics.
- Tests: `release_subsets` (stage I: every `es-number-log` corpus case on
  every claiming edition, re-checked against host `node` when installed),
  `release_sweep` (writes `release_classes.csv`: two IIR-identity classes,
  es2016 and es2021, split by numeric separators), and unit tests for
  exact-match resolution, escaping and suggestions.

### Changed

- The hard-coded `SOURCE_EDITION = Es2020` is gone: `compile_source` and
  `run_source` now go through `compile_source_at(None)`. Their `String`
  errors are unchanged, byte for byte; their modules now record
  `release: Some("es2020")`.
- No request falls back to another edition (LANG84 C4). `es1`, `es3`,
  `es5`, `es2015` (source evidence pending), `es2026` and the `js1.x`
  rows are `ReleaseNotAvailable`; anything else is `UnknownRelease`, echoed
  escaped and truncated, with up to five suggestions.

