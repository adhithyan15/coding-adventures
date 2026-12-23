## [0.1.1] - Unreleased

### Fixed

- Eliminated runtime grammar loading: `create_lexer/0` now imports a pre-compiled grammar module (`CodingAdventures.MosaicLexer.Grammar`) instead of `File.read!`-ing `mosaic.tokens` from `code/grammars/` on every call. The old code walked out of the installed package's own directory to a monorepo-relative path that a published Hex package does not ship, so `mix deps.get` + first use would raise `File.Error` (enoent). Recompiling `mosaic.tokens` via `grammar-tools compile-tokens` surfaced one pre-existing validation warning — `escapes: standard` is not yet recognized by the compiler's validator (only `"none"` is) — which is unrelated to this change (the runtime `TokenGrammar.parse/1` path never ran that validator) and does not affect lexer behavior; all 43 existing tests still pass unmodified.

