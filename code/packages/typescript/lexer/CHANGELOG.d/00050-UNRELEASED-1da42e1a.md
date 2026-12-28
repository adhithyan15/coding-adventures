## [Unreleased]

### Added

- **`GrammarLexer.claim()`** (#22384). Returns `true` the first time it is
  called and `false` ever after. The lazy parser
  (`GrammarParser.withLexer`) claims its lexer and refuses one already
  claimed, so two parsers never drive one lexer. Claiming changes nothing
  else.
- **F10 bracket-scoped regions.** Two transition actions,
  `open-region GROUP on paren|bracket|brace` and `close-region`, keep a stack
  of region frames separate from the group stack. A frame remembers the
  bracket depth at which its region opened. Whenever the lexer is back at
  that depth, the region group's own patterns are tried first, exclusively,
  before the active group. That is how the `}` that ends a template
  substitution is read as `TEMPLATE_MIDDLE`/`TEMPLATE_TAIL` whatever
  `set-mode` rules fired inside it, while the `}` of an object literal inside
  the substitution stays an ordinary brace. The lexer names no mode and no
  language. `close-region` with nothing open is a no-op. More than
  `MAX_REGION_FRAMES` (256) open frames is a `LexerError`. Frames are part of
  `LexerSnapshot` (`regionFrames`, frozen) and are reset at the start and end
  of `tokenize()`. Regions apply in the standard, one-at-a-time and
  indentation paths, and before a `nextToken(mode)` override. Exports the
  `RegionFrame` type. The constructor refuses an `open_region` action
  without a group or with a bracket kind other than paren/bracket/brace
  (possible only in a grammar object that skipped the parser).
  When the region group matches nothing at a frame's depth and the next
  character is the frame's closing bracket, the frame is popped (the region
  was never closed), whatever token or LEX_ERROR then reads the bracket.
  Without this an unterminated `` `${ `` followed by n `}` rescanned to the
  end of the input at every brace, O(n²); each frame now costs at most one
  failed scan.

### Fixed

- Bracket depths are counted from the raw text a pattern matched, not from
  the token's value. A STRING token `"}"` has the value `}` once its quotes
  are stripped, and was counted as a closing brace: it lowered
  `bracketDepth()`, and in indentation mode a string `"("` held the line
  open so the next NEWLINE was swallowed. With regions it would also have
  ended a template substitution early.

- **F12 phase 1: one token at a time** (#21879). `GrammarLexer.nextToken(mode?)`
  lexes a single token, `snapshot()` records every piece of state the next
  token depends on (position, line and column, group stack, skip flag, last
  token, bracket depths, pending trivia, token index, token count) as a frozen
  `LexerSnapshot`, and `restore()` returns to one. A `mode` argument lexes that
  one token in another group; the active group and the F10 transitions are
  untouched by it. Characters that match nothing become one-code-point
  `LEX_ERROR` tokens and a reserved word becomes one `LEX_ERROR` for the whole
  word, so the error is the parser's to report if it needs the token; no rule
  can consume one, so reaching it is fatal. `maxTokens` still throws, counting
  from the restored snapshot. `restore()` accepts only snapshots this lexer
  issued (a private `WeakSet`), so a copied or hand-built snapshot with a NaN
  position or count cannot hang the lexer or lift the cap. The
  methods refuse on-token callbacks, post-tokenize hooks and indentation and
  layout modes, which work on the whole stream. `tokenize()` is unchanged,
  except that it refuses a lexer already lexing one token at a time; a lexer
  that ran `tokenize()` likewise refuses the one-at-a-time methods. The
  pre-tokenize hooks apply all at once or not at all. `offset()` reports
  the characters consumed so far, so a token source can charge re-lexing
  by what the lexer actually redid.
  Tests check `nextToken()` against `tokenize()` on the Python, Ruby and
  ES2025 grammars, with and without source info.

### Security

- **F12: a `LEX_ERROR` ends the stream** (#21931, MEDIUM). `nextToken()` used
  to turn unmatched text into a one-code-point `LEX_ERROR` and lex on. A
  pattern that scans to the end of the source before failing (an
  unterminated `'…`, `"…` or `` `… `` in ES2025) was then retried at every
  quote, so pulling tokens to EOF was O(n²): 200 KB of `'\` took about 15 s.
  Now, after a `LEX_ERROR`, every call in any mode returns EOF just after it
  without scanning, until `restore()`; the same input takes about 2 ms. No
  grammar rule can consume a `LEX_ERROR`, so nothing after one was reachable
  without a restore anyway. `LexerSnapshot` gains `stoppedAtLexError`: a
  snapshot taken after the error restores the stopped state, one taken
  before clears it. An unknown mode still throws first. The EOFs count
  toward `maxTokens` like the EOFs at the end of the source.
- **F12: snapshots are O(1)** (#21931, MEDIUM). `snapshot()` copied the
  group stack, so a parser keeping one snapshot per token inside deep
  nesting used O(tokens × depth) memory: 24,000 snapshots at depth 2,000
  retained about 344 MB. The group stack is now a persistent,
  structure-sharing stack (`src/persistent-stack.ts`, frozen nodes): push,
  pop (never below the start mode), set-mode, the active group and the
  depth are all O(1), and a snapshot shares the current node instead of
  copying it. The same case now retains about 6 MB. Snapshots are instances
  of a private frozen class; `groupStack` is unchanged in type and content
  but is now a getter that builds its frozen array on first read and shares
  it between snapshots of the same stack. `pendingTrivia` is copied as
  before; between `nextToken()` calls it is empty (each token takes it as
  leading trivia), and empty lists share one frozen value. `restore()`
  still accepts only snapshots its own `snapshot()` issued, including
  against objects built with the snapshot class's constructor.

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).

### Fixed

- A skip pattern that matches the empty string (for example `[ \t]*`) no
  longer hangs `tokenize()`: an empty skip match now counts as no match.
- Match grammar regular expressions against the original source with sticky
  offsets instead of allocating the unread suffix for every token. Add an
  optional `maxTokens` emission bound for untrusted inputs.
- Removed the tokenizer's dead local `peek` helper so strict downstream
  TypeScript builds do not fail on an unused declaration.

