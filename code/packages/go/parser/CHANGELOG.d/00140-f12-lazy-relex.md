# F12 phase 2: lazy lexing and parser-driven re-reading

The Go port of spec F12 §2-§7 (issue #21952, "Parser + grammar-tools (T2)"
cell), after the TypeScript reference and the Rust port.

## Added

- `NewGrammarParserWithLexer[S](lx ResumableLexer[S], grammar, opts)`: a
  `GrammarParser` that pulls tokens from a lexer as it parses and, where the
  grammar's `relex:` rules (`ParserGrammar.Relex`) allow it, re-reads a token
  in another lexer mode when the grammar expects something else there.
  `*lexer.GrammarLexer` satisfies `ResumableLexer[lexer.LexerSnapshot]`.
- `(*GrammarParser).RelexStats()` returning `RelexStats{Attempts, Work,
  Budget}`, deterministic like Rust's `relex_stats()`.
- Limits as exported constants: `RelexCapFactor` 4 and `RelexCapBase` 64
  (attempt cap 4 × relexable + 64); `RelexWorkFactor` 16, `RelexCharFactor`
  8 and `RelexWorkBase` 2^20 (budget 16 × rules × tokens + 8 × bytes + 2^20).
- Sentinel errors: `ErrRelexLimit`, `ErrRelexBudget`, `ErrLexerFailed`,
  `ErrLazyParserReused`, `ErrLazyPreParseHooks`, `ErrInputDoesNotLex`,
  `ErrOffsetBackwards`.

## How it works

- `token_source.go`: the stream is a pure function of the source and an
  override map (token index → mode). A re-read at `i` cuts the overrides at
  `i` and later, adds `(i, mode)`, truncates and re-lexes from a lexer
  snapshot; undo restores the saved overrides. Snapshots are kept only for
  relexable or overridden tokens, and each (index, mode) reading is cached,
  so a position tried again is never lexed again.
- `relex.go`: look-then-commit re-reads, an undo log unwound by every failed
  element, lookahead, separator without an element, and growth attempt that
  does not grow; memo invalidation by buckets indexed by each entry's
  furthest examined token, with the moved entries stashed in the log and put
  back on undo. Memo entries stay in the token-slice engine's chains, so
  results, heights and the flat tree are shared code.
- An EOF after a LEX_ERROR never counts as success (checked twice).
- The token-slice path is untouched in behaviour and essentially in cost:
  one `slow` flag gates all lazy work in `match`, and `tok`, `memoInsert`
  and `skipNewlines` stay inlinable. Cachegrind counts of the instructions
  in this package versus the previous engine (60 iterations, one CPU):
  expression +1.1%, strace +0.7%, TypeScript +0.2%.

## Tests

- `relex_test.go` (55 tests): every TypeScript and Rust relex case
  (regex versus division, rollback on error, undo charged to the budget, the
  scan cache never rescanning, linearity with one correction per statement
  measured by the deterministic counter: 8× the statements cost exactly
  8× the attempts and at most 9× the work, the attempt
  cap, budget exhaustion with a stable message) plus fault injection and
  unit tests of the token source.
- `relex_differential_test.go`: lazy versus token slice over 306 repo
  grammar/corpus pairs (38,655 comparisons, trees and errors identical) and
  random token streams.
- `relex_oracle_test.go`: random re-reading over 16 grammars checked against
  a conservative memo, the source spelling and grammar derivability.
- `relex_example_test.go`: a runnable example.
- 31 negative controls (each guard broken, the suite shown to fail, the file
  restored and checked by sha256): 30 caught. The negative-lookahead undo is
  redundant by construction (the lookahead's own failure undoes it too) and
  is kept as defence in depth.
- Coverage 98.5% of the package's statements; `go test -race` passes.
