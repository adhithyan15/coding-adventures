# Changelog

All notable changes to the `@coding-adventures/parser` package will be documented in this file.

## [Unreleased]

### Added

- **F12 phase 2: parser-driven lexical goals** (#21879).
  `GrammarParser.withLexer(lexer, grammar)` parses from a lexer instead of a
  token array, through a lazy `LexerTokenSource`. When the grammar expects
  token T and finds U, and a `relex:` rule says `T from U in mode M`, the
  parser re-reads that token in mode M; on success it goes on, and later
  tokens are re-read lazily.
  - The token stream is a pure function of an override map (token index to
    mode), so an undo record holds only override entries and undoing
    re-lexes instead of storing tokens. Lexer snapshots are kept only for
    tokens a rule may re-read.
  - Re-reads made while matching an element that fails, inside a positive
    or negative lookahead, or in a left-recursion growth attempt that does
    not grow, are undone newest first.
  - Each memo entry records the highest token index its computation looked
    at (`maxExamined`, lookahead included). Accepting a re-read of token p
    moves the entries that looked at p or later into the undo record;
    undoing it drops the entries computed from the new tokens and puts
    those back. Left-recursion guards are never moved.
  - Attempts are capped at `RELEX_CAP_FACTOR x relexable tokens +
    RELEX_CAP_BASE` (4 and 64). Total work is one counter: once anything
    was re-read, every element match, memo hit and rebuilt node, skipped
    newline, token lexed or peeked, override entry moved, memo bucket
    visited and memo entry moved is charged, up to
    `RELEX_WORK_FACTOR x rules x tokens seen + RELEX_CHAR_FACTOR x
    characters seen + RELEX_WORK_BASE` (16, 8 and 2^20); past either limit the parse fails closed. Three security-review
    rounds each found a path an earlier, narrower budget missed; charging
    every step closes them together. Ordinary ES2025 code costs about
    1.2 x rules x tokens, and a calibration test keeps it under a quarter
    of the budget. `relexStats()` reports attempts, work and budget.
  - A parser built `withLexer` is single-use.
  - The parser peeks at a reading first (`TokenSource.peekAt`, which
    changes nothing) and commits it with `relexAt` only if it fits. The
    source reports its work through `workCount()` (tokens lexed plus
    override entries moved). Fourth security review: committing and
    undoing a failed reading moved every later override twice, uncharged,
    which made a walk below many accepted re-reads quadratic (28 s for
    16 KB); the same input now takes 0.15 s and grows linearly.
  - `LexerTokenSource` caches each reading of a token that may be re-read,
    by mode, with the lexer state after it; readings at index i survive a
    truncate at i. Work counts the characters each lexed token consumed
    (`ResumableLexer.offset()`), and the budget gains
    `RELEX_CHAR_FACTOR (8) x charsSeen()`. Fifth security review: a retried
    position redid the lexer's work there (a long whitespace run, or a
    pattern scanning to the end and failing) for one unit each; 1 MB took
    24 s at 7% of the budget, and now takes under 1 s.
  - Each re-read costs what it changes: memo entries are also filed by
    `maxExamined` (`PackratMemo`, indexed only for lazy parsers), overrides
    are kept sorted by index and snapshots in a length-truncated array.
    Security review found the first draft quadratic (16,000 corrected
    statements took 16 s); they now take about 0.25 s, and a test checks
    that 4x the input stays under 9x the time.
  - A separated repetition undoes its separator's re-read when no element
    follows the separator.
  - `LEX_ERROR` tokens never match a token reference or a literal.
  - Pre-parse hooks are refused with `withLexer`.
  - Parsers built from token arrays behave exactly as before; their token
    reads now go through one helper, `tokenAt()`.

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).

### Fixed

- Grammar trace output now uses a small platform-neutral sink: Node consumers
  retain `process.stderr`, while browser consumers fall back to `console.error`.
  Downstream browser typechecks no longer require Node's ambient `process` type.

## [0.3.0] - 2026-04-18

### Added

- Optional rich source preservation for `GrammarParser` via
  `{ preserveSourceInfo: true }`.
- Optional AST node metadata fields:
  - `startOffset` / `endOffset`
  - `firstTokenIndex` / `lastTokenIndex`
  - `leadingTrivia`
- Cached grammar-parser nodes now rebuild token-derived metadata instead of
  dropping it on memoized parses.

## [0.2.0] - 2026-03-23

### Added

- `GrammarParserOptions` interface exported from `src/grammar-parser.ts` and `src/index.ts`.
- Trace mode in `GrammarParser`: pass `{ trace: true }` as the third constructor argument to enable per-rule trace output on `process.stderr`.
  - Each rule attempt writes a `[TRACE]` line of the form:
    `[TRACE] rule '<name>' at token <index> (<TYPE> "<value>") → match|fail`
  - Output goes to stderr so it does not interfere with any structured stdout output.
  - Trace is written only for non-cached rule attempts; cached hits are transparent.
  - With `trace: false` or no options, no stderr output is produced (default behavior unchanged).
- 8 new trace-mode tests in `tests/grammar-parser.test.ts`:
  - Correct parse result when trace is on.
  - `[TRACE]` lines appear on stderr.
  - Each trace line matches the canonical format (validated via regex).
  - Both `→ match` and `→ fail` outcomes appear for non-trivial input.
  - No stderr output when trace is disabled (default and explicit `false`).
  - Token identity (type + value) is present in trace output.
  - Assignment input works correctly with trace enabled.

### Fixed

- Added `@coding-adventures/state-machine` as an explicit dependency to `package.json` so that the transitive dependency from `@coding-adventures/lexer` resolves correctly during `npm install`.

## [0.1.0] - 2026-03-19

### Added

- **Hand-written recursive descent parser** (`Parser` class)
  - Parses token streams into typed AST nodes (`NumberLiteral`, `StringLiteral`, `Name`, `BinaryOp`, `Assignment`, `Program`)
  - Implements operator precedence via grammar rule nesting (multiplication/division before addition/subtraction)
  - Left-associative operator parsing
  - Parenthesized expression support for precedence override
  - Assignment statement parsing with LL(2) lookahead
  - Expression statement parsing
  - `ParseError` class with token location information

- **Grammar-driven parser** (`GrammarParser` class)
  - Interprets EBNF grammar rules from `.grammar` files at runtime
  - Produces generic `ASTNode` trees (language-agnostic)
  - Supports all EBNF constructs: Sequence, Alternation, Repetition, Optional, Group, TokenReference, RuleReference, Literal
  - Backtracking for alternation handling
  - Automatic newline skipping within expressions
  - `GrammarParseError` class with optional token location
  - Helper functions: `isASTNode()`, `isLeafNode()`, `getLeafToken()`

- **Full test suite** with >80% coverage
  - Hand-written parser tests: atoms, binary ops, precedence, parentheses, assignments, multiple statements, error handling, end-to-end
  - Grammar-driven parser tests: same coverage using actual `python.grammar` file

- Knuth-style literate programming throughout all source files
- TypeScript port from Python `lang_parser` package
