# Changelog

All notable changes to the parser package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased] — a token source that failed stays failed (#22384)

### Security
- `LexerTokenSource.peek_at` now puts the lexer back in a `finally`. A
  lexer that raised while a token was peeked used to leave the lexer at the
  peeked token, and the next read would have repeated part of the input.
- After any error (`RecursionError` and `KeyboardInterrupt` included), every
  later `token_at`, `fill`, `peek_at`, `relex_at` and `undo` raises
  `TokenSourceError` naming the first error. The first error itself
  propagates unchanged. The parser never reused a failed source (a lazy
  parser is single-use and turns a source error into `LexerFailedError`),
  so this is defence in depth, matching the TypeScript port (#22388).
- A failure also empties `tokens` in place, so the parser, which reads the
  buffer directly, falls through to `fill` and gets the error too, and the
  first error is the one kept. A call that returns after the source broke
  during it (a re-entry refusal the lexer caught) raises too.
- A call into the source while another call runs (a lexer holding its own
  source and calling back in) is refused and breaks the source: it would
  change the buffer under the outer call.
- Tests: a raising peek leaves the lexer where it was; every call after an
  error raises; a `RecursionError` breaks the source too; a call from
  inside a call breaks it; a failure empties the buffer; a healthy source
  is unaffected. Removing the `finally`, the poisoning, the re-entry check
  or the emptying fails them.

## [Unreleased] — F12 phase 2: lex as it parses, re-read on mismatch (#21952)

### Added
- `GrammarParser.with_lexer(lexer, grammar)`: a parser that pulls tokens
  from an injected `ResumableLexer` (`snapshot`, `restore`,
  `next_token(mode)`, `offset`; `lexer.GrammarLexer` is one) as it parses,
  and applies the grammar's `relex:` rules (`ParserGrammar.relex`): when the
  grammar expects `T`, finds `U`, and a rule says `T from U in mode M`, the
  token is peeked in mode `M` and, if it is a `T`, re-read for good.
- `lang_parser/token_source.py`: `LexerTokenSource`, the lazy token buffer
  over a lexer, modelled as a pure function of an override map (token
  index -> mode) kept sorted with `bisect`. Lexer snapshots are kept only
  for tokens that may be re-read; each reading of such a token is cached by
  mode with the lexer state after it; undo records hold only override
  entries. The stream ends at EOF or at a `LEX_ERROR`. Work (tokens lexed
  plus characters consumed, readings reused, overrides moved) is counted.
  A lexer exception, or an `offset` that moves backwards or is not an
  `int >= 0`, becomes `TokenSourceError` (`RecursionError` passes through).
- `lang_parser/relex.py`: `LazyState`, the memo bookkeeping (examined marks,
  buckets, the undo log with its stash, seed marks), `RelexStats`, and the
  limit constants `RELEX_CAP_FACTOR`/`RELEX_CAP_BASE` (attempt cap
  `4 × relexable tokens seen + 64`) and `RELEX_WORK_FACTOR`,
  `RELEX_CHAR_FACTOR`, `RELEX_WORK_BASE` (work budget
  `16 × rules × tokens seen + 8 × characters seen + 2**20`).
- Refusals, all `GrammarParseError` subclasses with the Go port's message
  texts: `RelexLimitError`, `RelexBudgetError`, `LexerFailedError`,
  `LazyParserReusedError`, `LazyPreParseHooksError`,
  `InputDoesNotLexError`. `GrammarParser.relex_stats()` reports attempts,
  work and budget (all zero for a token-list parser).
- Soundness, as in the Go/TypeScript/Rust ports: re-reads are undone newest
  first when a failing element finishes, after every lookahead, when a
  separator matches with no element after it, and when a left-recursion
  growth attempt does not grow. Memo entries carry the furthest token their
  computation looked at and are moved aside on a re-read at or before it,
  then put back on undo; in-progress entries (guards, seeds) never move. A
  memo hit raises the caller's mark to the entry's (or, for a growing seed,
  the seed's) mark, and a hit on a seed whose tokens the growth attempt in
  progress re-read fails (the Go review's stale-seed finding). Failure
  information at or past a re-read token is reset.
- One work counter for everything after the first re-read attempt: element
  matches, memo hits, stale-seed checks, skipped newlines, node-position
  walk steps, tokens lexed and their characters, readings reused, overrides
  moved, memo buckets and entries visited and moved. Over the budget the
  parse fails closed.
- Tests: `test_relex.py` (port of the Go `relex_test.go`: undo, memo
  invalidation, LEX_ERROR, cap and budget, linear scaling, token source
  contract and faults, recursion depth equal to the list path within 4
  levels), `test_relex_oracle.py` (16 random-input grammars against the
  conservative-memo, spells-the-source and derivability oracles; 400 random
  indirect-left-recursion grammars; the memo-hit and stale-seed
  regressions), and `test_relex_differential.py` with the frozen oracle
  `tests/_legacy_grammar_parser.py`: over every `.grammar`/`.tokens` pair in
  `code/grammars`, the token-list parser and the lazy parser must both give
  exactly the pre-T2 parser's result.

### Changed
- None on the token-list path: `with_lexer` swaps in lazy twins of
  `_current`, `_parse_rule` and `_match_element` on the instance, so a
  parser built from a token list runs the same code as before (the
  differential test holds it to that, byte for byte), and a lazy parse uses
  the same number of frames per grammar level.
- Formatting only: a stray blank line in `parser.py`'s import block is
  removed, so `ruff check src` passes for the whole package.

### Security (review of the T2 branch)
- **Relex tables are hashed, and capped.** The rules' `from` kinds were a
  list (de-duplicated by membership, O(K²) to build), every token lexed was
  checked against each of them (`any(token_has_type(...))`, O(K) per
  token), and every mismatch scanned the target's `(from, mode)` list. None
  of it was charged to the work budget, and a `.grammar` file may name up
  to 4096 × 64 kinds: the review measured 14.7 s to build a parser and
  about 60 ms per token at 1024 rules. Now `_compile_relex` builds a
  `frozenset` of kinds and `alts[target][from] -> mode` (first mode wins,
  as the scan in grammar order gave), in time linear in the pairs; the
  source tests `token_type_name(token) in relexable` after the LEX_ERROR
  check, and a mismatch is one dictionary lookup. That is the same answer
  as `token_has_type` because `TokenType` is a plain `Enum` with no aliases
  (a test pins it). Hand-built grammars are held to grammar-tools' new
  `MAX_RELEX_PAIRS` (4096 (target, from) pairs; `ValueError`).
- **A lazy parser needs a fresh lexer.** `with_lexer` accepted a lexer
  part-way through its input, so after a first lazy parse of
  `"evil admin 42 ok"` failed, a second parser over the same lexer accepted
  `42 ok`. `LexerTokenSource` now requires `lexer.offset == 0` and claims
  the lexer for the life of the lexer object; a lexer not at the start, or
  already claimed by another source, is refused at construction with the
  new `LexerInUseError` (a `ValueError`, exported). The claim is kept in a
  weak, identity-keyed table rather than written onto the lexer, so the
  source never mutates an object it was lent; the offset is checked first,
  so a refused lexer stays unclaimed. A lexer must therefore support weak
  references (every ordinary class does).
- Tests: `tests/test_relex_hardening.py`. The cost tests count comparisons
  with a counting `str` subclass as the token type, rather than timing:
  the same handful with 1 kind and with 4096, where a scan made at least
  one per kind. 15 negative controls (each guard broken in turn, the
  original file restored by sha256) each fail at least one test.
- Two existing tests now give their scripted lexer an offset of 0 for the
  construction check before the bad offsets they exercise.

### Security (second review round)
- **The reading cache is keyed by mode.** `LexerTokenSource._readings[i]`
  was a list of `(mode, token, state)` searched in order on every lex at
  index `i`, so each attempt at a token compared its mode with every mode
  tried there before: uncharged work that grows with the modes a grammar
  declares (the review counted 982M comparisons at 4096 groups against
  about 1M units of charged work). It is now `dict[mode, (token, state)]`,
  one hashed probe; `_truncate` drops whole indexes, so it is unchanged.
  On the review's grammar at 1024 groups and 2000 tokens the comparisons
  fall from 6,166,400 to 8,064 with the same attempts and work. Test: the
  counting-`str` mode finds its reading with the same few comparisons
  after 1 and after 512 modes were tried at the token, and a cached
  reading is reused only for its own mode. Negative control: a linear
  search of the dict fails the test (file restored by sha256).
- **The lexer must stay where the source left it.** The fresh-lexer check
  ran only in the constructor, and the caller still holds the lexer:
  `p = GrammarParser.with_lexer(lx, g); lx.next_token(); lx.next_token();
  p.parse()` accepted `42 ok` out of `"evil admin 42 ok"`. The source now
  keeps an expected offset: 0 at the start, the token's end after each
  lex, and the saved offset on every restore (each saved state and each
  cached reading is stored with its offset). Before lexing from the
  lexer's current state, before snapshotting the state before a token,
  and before a peek, it checks the lexer is there; otherwise
  `TokenSourceError` ("the lexer was moved by something other than its
  token source (offset X, expected Y) ..."), which the parser reports as
  `LexerFailedError`. The check is by offset: a move undone exactly is not
  seen and changes nothing. Tests: a move before `parse()`, a move during
  it, a move undone exactly (control), a relex-heavy parse whose restores
  must all reset the expected offset (control), a peek after a move, and a
  move after an undo that a cached refill would otherwise hide. The
  backwards-offset test's scripted offsets now start each token where the
  last ended. 7 negative controls (each check removed, each reset of the
  expected offset removed) each fail at least one test.

### Notes
- Unlike the Go port, this engine runs a growth attempt after every
  successful rule (any rule may be left-recursive), so a grammar can make a
  few more re-read attempts here than in Go for the same input; the
  attempt counts asserted by the tests say where.

## [Unreleased] — F12 phase 1: never consume a LEX_ERROR token (#21952)

### Added
- `GrammarParser` refuses an F12 `LEX_ERROR` token (type name
  `"LEX_ERROR"`, `LEX_ERROR_TYPE_NAME`) in literal matches and token
  references, including a reference spelled `LEX_ERROR`. Each refusal still
  records its expected-token failure, so the error message names what was
  expected at the bad text. The grammar lexer's new `next_token()` returns
  such a token for text it cannot lex; without this guard a literal, which
  matches by text alone, would take a reserved word's `LEX_ERROR` (`x.enum`
  with `enum` reserved) as the keyword. Since nothing can step over a
  `LEX_ERROR`, the EOF after it never ends a parse successfully. Mirrors the
  Go (#22166) and Rust parser guards.
- `tests/test_lex_error.py`: literal and reference refusals, nullable start
  rules, an explicit EOF reference, a negative lookahead, an optional and a
  repetition before the error, and a hand-built `LEX_ERROR`, each with a
  positive control.

### Changed
- Formatting only: the one over-long line in `grammar_parser.py` is wrapped,
  so the file passes `ruff check`.

## [Unreleased]

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - Unreleased

### Added
- Initial package scaffolding with pyproject.toml, src layout, and test structure
