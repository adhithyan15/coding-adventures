# Changelog

All notable changes to the `@coding-adventures/parser` package will be documented in this file.

## [Unreleased]

### Security

- **One fresh lexer per lazy parser, and the relex caps for hand-built
  grammars** (#22384, the TypeScript twin of Go's #22360 and Python's
  #22366).
  - `ResumableLexer` gains `claim(): boolean`. `LexerTokenSource`, and so
    `GrammarParser.withLexer`, refuses a lexer whose `offset()` is not 0,
    or one whose `claim()` does not return `true`. It throws
    `LexerInUseError` (exported). The offset is checked first, so a refused
    lexer stays unclaimed.
  - This closes the Python port's repro. A lexer left partway through its
    input by a failed parse, handed to a second parser, gave a tree for a
    suffix of the source.
  - The source keeps an expected offset, and keeps every saved state with
    its offset. Before lexing or saving a state it checks the lexer is
    there, and throws `LexerMovedError` (exported) when something else has
    moved it.
  - `withLexer` holds a grammar built in code to grammar-tools'
    `MAX_RELEX_RULES`, `MAX_RELEX_FROM` and the new `MAX_RELEX_PAIRS`. It
    checks before the lexer is touched and throws `GrammarParseError`.
  - The relex lookups and the reading cache were already hashed in this
    port.
  - The security review's first round found two more things, both fixed:
    - **A source that threw is unusable.** A `LexerTokenSource` whose
      lexer threw in the middle of a peek used to leave the lexer behind
      token `i`, so the next reads duplicated part of the input. A peek now
      always puts the lexer back. Any error also breaks the source for
      good: every later call rethrows the first error.
    - **Every way of building a parser follows the same rules.** The
      constructor now applies the relex caps itself, so passing `_source`
      no longer skips them. A token source can drive only one parser (a
      module-private `WeakSet`).
  - New tests in `tests/relex-hardening.test.ts`. Seven negative-control
    mutations were each caught.

### Added

- **Nesting limit for `GrammarParser`** (#21928). Nested input used to
  recurse until the JavaScript stack ran out: a few dozen nested
  parentheses through the ts5.8 grammar (about 35), or 200 nested template
  substitutions in a synthetic token stream, threw
  `RangeError: Maximum call stack size exceeded`, a denial of service on
  hostile input.
  - At most `DEFAULT_MAX_RULE_DEPTH` (256) rules may be open at once, at
    most `DEFAULT_MAX_RULE_DEPTH * FRAMES_PER_RULE` (1,280) of the
    parser's own stack frames, and no tree may be taller than 256 nodes.
    Past any of them, `parse()` throws a `GrammarParseError` with
    `depthExceeded: true` and the message
    `input nests deeper than the supported limit (256)`
    (`DEPTH_EXCEEDED_MESSAGE`, the same words as the Rust port).
  - The frame bound is what keeps the stack safe. Counting rules alone
    does not: between one rule and the next the parser holds a frame for
    every grammar element on the path, so the stack a rule level costs
    depends on how the grammar is written. With only the rule limit, a
    synthetic grammar with 20 wrapper elements per rule level overflowed
    at 146 to 157 open rules, a left-recursive grammar
    (`expr = expr "+" term | term`, `term = "(" expr ")" | "1"`) at 943,
    and q's `if` nesting at 774 (3.0 times the limit, not 4). The count
    is kept in `matchElement`, which every recursive path passes through:
    2 per element (itself and the per-kind method it calls), 1 per open
    rule and 1 while a left-recursive match grows.
  - The refusal is thrown, not returned as a failed match, so it is never
    memoized and no alternative, optional, repetition or negative
    lookahead can backtrack past it into a different reading. It is sticky:
    `parse()` again rethrows it. The limit is checked after the memo, so a
    memo hit (or a left-recursion seed) is replayed at any depth.
  - The tree height is bounded separately because growing a left-recursive
    match is a loop: `expr = expr PLUS NUMBER | NUMBER` on 20,000 terms
    built a 20,000-node spine with one rule open, and the parser's own
    walk to each node's first token overflowed the stack.
  - `GrammarParserOptions.maxRuleDepth` lowers the limit (1 to 256), and
    the frame limit with it; a higher value is refused with a `RangeError`
    at construction.
  - Measured (Node 22, x64, cold process, default 984 KB stack): with
    both limits removed, every grammar tried overflowed at 6,783 counted
    frames or more (synthetic wrappers of every element kind, the
    left-recursive grammar, and the in-repo grammars' nesting shapes), so
    1,280 leaves 5.3x headroom. Frames are bigger on arm64: on a macOS
    arm64 CI runner the widest synthetic grammar overflowed at 5,819, so
    the headroom there is 4.5x. (A factor of 6, 1,536 frames, left only
    3.8x on that runner, and the headroom test caught it.) A test
    re-measures it on every run for
    synthetic grammars with 20 and 40 wrappers, the left-recursive
    grammar, q, JSON, csharp 7.0 and ruby, and fails below 4x. Grammars
    spending more than 5 frames per rule stop short of 256 rules on deep
    nesting (JSON arrays at 90 levels, 184 rules; q's `if` at 104 rules;
    csharp 7.0 and ruby parentheses at 226 and 232). Real code needs far
    less: the deepest of 696 ES2025 corpus files needs 54 open rules and
    306 frames.
  - Tests cover nested parentheses and templates under, at and one past
    each limit, far past it, left-recursive chains, the option, fail-closed
    behavior against four lenient fallbacks, memo hits at the limit and a
    re-read before the nesting, each with a negative control that removes
    the limit and gets the `RangeError` back.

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

- Rule and element matching use about half the stack per rule level, so
  the limit above can be four times under the overflow point. The single
  `matchElementBody` switch reserved every case's 39 registers in every
  frame on the descent; it is now a small dispatcher (`matchElement`) and
  one method per element kind, and `parseRule` hands memoizing and
  left-recursion growth to `finishRule`, a frame that exists only after the
  body returned. Behavior is unchanged. JSON arrays went from overflowing
  at 569 open rules to 1,110.
- Children are appended with a loop instead of `push(...items)`, which
  passes every item as a call argument and overflows on its own for a
  very long list.
- The relex cost test "does not redo the lexer's work at a position it
  keeps trying" grows its left-recursive rule 250 times instead of 4,000,
  to stay under the new tree-height limit; the long whitespace run it
  charges is unchanged.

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
