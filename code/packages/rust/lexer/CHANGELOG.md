# Changelog

All notable changes to this package will be documented in this file.

## Unreleased — F12 phase 2b: scan cache for the incremental path

### Security
- **Re-lexing no longer repeats regex scans.** A pattern can read far past
  what it matches: `QS = /"[a-z]*"/` on `"aaaa…a!` reads the whole run,
  fails, and `Q = /"/` then takes one character. The F12 parser rewinds
  and re-lexes the tokens after every re-read, and a token source can only
  charge the characters a token consumed (one here), so a 100 KB input
  could make the parse quadratic inside every parser limit (783 ms for
  102 KB, 47 s for 300 KB, release build; an unterminated `/* …` skip
  pattern did the same).
- The incremental path (`snapshot` / `restore` / `next_token_in_mode`) now
  caches what each scan found: for token patterns, keyed by byte position
  and the group actually used (after the template and mode overrides), the
  pattern that matched and the match length, or "none"; for skip
  patterns, keyed by byte position, the match length or "none". The E1
  guards read only position facts, and the source is final once the
  pre-tokenize hooks have run, so the key is complete. Keyword and
  reserved-word resolution, value processing, flags and transitions still
  run per token. Each (position, group) is scanned at most once, the cache
  is not part of a snapshot (it is a pure function of the source), and its
  memory is one entry per position and group lexed. The same inputs now
  take 25 ms and 0.58 s, and the skip-pattern variant 21 ms and 0.58 s
  (48.5 s before).
- No scan on the incremental path bypasses the cache. A group name the
  grammar does not define still reaches the lexer: the template override
  picks `template` / `template_div` after any `TEMPLATE_HEAD` token, and
  `parse_token_grammar` accepts a `push` or `set-mode` to an undeclared
  mode. Such a name scans the default patterns (twice if it is a flat
  mode), so it is keyed by that list: two reserved ids
  (`UNDEFINED_GROUP`, `UNDEFINED_FLAT_GROUP`) beside the real groups'.
  Before, these names were scanned afresh on every rewind (300 KB behind
  a `t ` or `k ` prefix: 49 s, release); now 0.97 s and 0.68 s, both
  stopped by the work budget. Tests:
  `the_template_override_into_an_undefined_group_is_cached_too`,
  `a_push_or_set_mode_to_an_undeclared_mode_is_cached_too`.
- **Known gap (issue #21944).** The cache stops *repeated* scans, but the
  first scan at each position is still charged only for the characters
  its token consumed. When the F12 parser peeks a re-read mode at a
  position `tokenize()` never scans in that mode, a pattern there that
  reads to the end of the input and fails costs O(n) per attempt, O(n^2)
  overall (80 KB: 3 s, release). Plain `tokenize()` has the same gap for
  ordinary patterns (#21925, #21933); one fix will charge the bytes a
  failed scan examined on every path.
- `tokenize()` never builds or reads the cache; its output is unchanged.
  `try_match_token_in_group` and `try_skip` now share one scanning routine
  with the cached path, so both read patterns in the same order.
- Tests: `rewinding_never_repeats_a_scan_at_the_same_position_and_mode`
  counts regex searches (a `#[cfg(test)]` counter) across repeated
  restores, in two modes, through a failing long string scan and an
  unterminated comment skip; `tokenize_does_not_build_a_scan_cache`.

## Unreleased — F12 phase 2: what the re-lexing parser needs

### Added
- `GrammarLexer::offset()` — the number of characters consumed so far,
  leading trivia (skip patterns) included. The parser's re-lexing token
  source charges source work by characters read, and a token's own
  position does not count the skipped text before it.
- `GrammarLexer::new_owned(String, &TokenGrammar) -> GrammarLexer<'static>`
  — a lexer that owns its source, for `GrammarParser::with_lexer`, which
  keeps the lexer for the whole parse and has no lifetime parameter.
  `new` now shares a private constructor with it and is unchanged.
- Tests (`tests/incremental_lexing.rs`): `offset` across trivia, multi-byte
  characters, EOF and `restore`; `new_owned` lexes exactly like `new`.

## Unreleased — F12 phase 1: resumable lexing

### Added
- `GrammarLexer::next_token_in_mode(Option<&str>)` lexes exactly one token.
  `Some(mode)` replaces the active group (and the template-substitution
  override) for that token only; the F10 transitions then run on the real
  group stack. At the end of the source it returns EOF on every call.
- `GrammarLexer::snapshot()` / `restore(&LexerSnapshot)`. The opaque
  `LexerSnapshot` holds the byte and char position, line, column, group
  stack, skip flag, last emitted token, bracket depths, template entry
  depths, the pending F11 gap flags and the end-of-stream flag, stamped
  with a per-lexer id from a global counter; `restore` refuses a snapshot
  another lexer issued. Snapshots are O(1) in time and memory: the group
  stack and template entry depths are now persistent `Rc`-linked stacks
  (new private `persistent_stack` module, with an iterative `Drop` so a
  million-deep stack does not overflow the call stack), and
  `last_emitted_token` is an `Rc<Token>`. Before this, one snapshot per
  token inside nested `${` cost tokens × depth memory (20 KB of source
  reached 322 MB).
- Deferred errors: where `tokenize()` reports `Unexpected sequence`,
  `next_token_in_mode` returns a `LEX_ERROR` token (`type_` `Name`,
  `type_name` `Some("LEX_ERROR")`) of one `char`; a reserved word becomes
  one `LEX_ERROR` token for the whole word. A `LEX_ERROR` ends the stream:
  later calls (in any mode) return EOF just after it without scanning,
  until `restore`. Lexing on made pulling quadratic: in es2025, `'\`
  repeated makes every failed STRING attempt scan to the end of the source
  (40 KB took 10 s in a debug build; 200 KB now takes about 40 ms).
- E8 `refuse` transitions are never deferred, and any error from
  `next_token_in_mode` rolls the lexer back to its state at entry, so a
  refused token cannot be skipped by asking again.
- Public message constants for the new refusals: `UNKNOWN_MODE_MESSAGE`,
  `FOREIGN_SNAPSHOT_MESSAGE`, `INCREMENTAL_UNSUPPORTED_MESSAGE`,
  `INCREMENTAL_AFTER_TOKENIZE_MESSAGE`, `TOKENIZE_AFTER_INCREMENTAL_MESSAGE`.
- New suite `tests/incremental_lexing.rs` (19 tests), including equivalence
  with `tokenize()` on the real `es2025.tokens` and `ts5.8.tokens` and a
  200 KB timing test; unit tests for snapshot structure sharing and the
  persistent stack.

### Changed
- The standard-mode loop body moved into one private step function that
  both `tokenize()` and `next_token_in_mode` call, so they cannot diverge.
  `tokenize()` output is unchanged for every grammar.
- The new API refuses (returns `LexerError`) indentation and layout modes,
  on-token callbacks, post-tokenize hooks, and a lexer that already ran
  `tokenize()`. `tokenize()` refuses a lexer that started lexing one token
  at a time, and `tokenize_with_ranges()` treats it as reused. Pre-tokenize
  hooks run once, on first use of the new API.
- No token cap: the crate has no `maxTokens` equivalent outside range
  capture, so none was added.

## Unreleased — indentation progress

### Fixed

- Leading hashes in indentation mode enter the comment path only when a skip
  pattern consumes input. Otherwise the lexer matches the hash as a token or
  returns the normal lexer error. A zero-width skip at a leading hash returns
  an error instead of repeating the line-start loop. Indentation mode rejects
  zero-width token matches before appending a token.

## Unreleased — LANG84 E6 automatic insertion

### Added
- `TOKEN_SYNTHETIC = 8`: the flag on the zero-width token that the parser's
  `@asi(T, C…)` element inserts (F11 "Automatic insertion"). `GrammarLexer`
  never sets it, so it always means "not in the source".

## Unreleased — LANG84 E1 line-start guards and E8 refusal transitions

### Added
- `GrammarLexer` honours `TokenDefinition::guard`: a `@line_start` pattern is
  tried only at offset 0 or right after a `\n` (so `\r\n` counts and a lone
  `\r` does not); an `@input_start` pattern only at offset 0. The check is one
  array read, independent of whether the preceding text was a token, a skip
  match, the built-in `NEWLINE` or built-in whitespace. Guards apply to
  token, group and skip patterns, and never reorder definitions.
- The F10 transition table evaluates LANG84 E8 `if` conditions:
  `space_before` reads the token's F11 `TOKEN_PRECEDED_BY_SPACE` flag,
  `space_after` peeks one character past the token (whitespace or end of
  input), `line_start` is E1's line start at the token's first character.
  A rule whose conditions fail is skipped like a failed `in MODE` guard.
- `TransitionAction::Refuse` stops lexing with a `LexerError` at the token:
  `token SLASH ("/") is not supported in mode 'beg' by this grammar`. The
  built-in `NEWLINE` can trigger it too.
- New suite `tests/position_guards_and_refusals.rs` (16 tests).

### Unchanged
- Grammars that use neither feature lex identically: the guard check passes
  every unguarded pattern, and rules without conditions behave as before.
- Security review follow-up (L4): `on NEWLINE if space_before` now sees the
  trivia before the line break (`a ⏎` with a trailing space). The built-in
  NEWLINE token still carries no flags (F11 hands its gap to the next token),
  so no emitted token stream changes; the condition reads the pending gap.

## Unreleased — `LexerContext` borrows the previous token

`LexerContext::previous_token` is now a borrow of the lexer's last emitted
token instead of a clone made for every on-token callback. A callback can
suppress any number of tokens in a row, and suppressed tokens never replace
the last emitted one, so the old clone copied the same token again for every
suppressed token. JavaScript's Annex B `-->` comment (javascript-lexer,
#17914) suppresses two tokens per line: a 1 MB string followed by 100,000
such lines allocated about 200 GB and took about 10 s. Lexing is linear
again. The public accessor `previous_token() -> Option<&Token>` is
unchanged; the callback context is consumed before the lexer records the
next emitted token.

## [Unreleased] — F11: tokens record the gap before them (LANG84 E6)

`GrammarLexer` now records, on every token it matches from a `.tokens`
pattern, whether anything was consumed between it and the previous emitted
token, and whether that gap held a line terminator. The `.grammar` adjacency
predicates (`@space_before`, `@no_newline_before`, …) read these bits. See
`code/specs/F11-grammar-token-adjacency-predicates.md`.

- **New flag `TOKEN_PRECEDED_BY_SPACE = 4`**, set after a skip-pattern match,
  the built-in whitespace skip (` `, `\t`, `\r`), a built-in `NEWLINE` token,
  a newline swallowed inside brackets in indentation mode, or a token
  suppressed by an F04 callback. `f -1` flags `-` but not `1`; `f-1` flags
  neither.
- **`TOKEN_PRECEDED_BY_NEWLINE` is now also set** on the token after a
  built-in `NEWLINE` token (so the answer does not depend on whether the
  parser keeps `NEWLINE` tokens), after a lone `\r`, after a suppressed token
  containing a line break, and in indentation mode (which previously left
  every token's `flags` as `None`). Skip matches containing a line terminator
  (including multi-line comments) set it as before.
- Token types, values, lines and columns are unchanged. `NEWLINE`, `INDENT`,
  `DEDENT`, `EOF` and layout virtual tokens keep `flags: None`.
- `flags` is now usually `Some(..)`. Code that tests bits with
  `flags.unwrap_or(0) & BIT` is unaffected; whole-token comparisons against
  `flags: None` fixtures need the new bit. The JavaScript ASI pass, the only
  previous reader of the newline flag, skips newlines as whitespace and is
  unaffected (javascript-parser: 263 tests pass).
- A token suppressed by an F04 callback that emits a replacement in its place
  (excel-lexer's `NAME` → `FUNCTION_NAME`) hands its gap to the first emitted
  token (OR'd into that token's own flags) and is not trivia for the next
  token, so `SUM(1)` leaves `(` unflagged. Only a suppression with nothing
  emitted becomes trivia. (Security review: the first version flagged `(`.)
- F10 mode switches and skip toggles need no special handling: the bits
  describe what was consumed, whichever group consumed it.
- New `tests/adjacency_flags.rs` (15 tests): skip patterns, multi-line
  comments, newlines inside tokens, built-in whitespace and `NEWLINE`, lone
  `\r`, F10 modes, `disable-skip`, indentation mode, callback suppression,
  context keywords, and unchanged values and positions.

## [0.8.0] — 2026-10-20 — F10 transitions fire on the built-in NEWLINE token

`GrammarLexer::tokenize_standard` now passes its built-in `NEWLINE` token (a
bare `\n` that no skip pattern consumed) to `apply_transitions`, exactly as it
does for tokens matched from `.tokens` patterns. Previously it emitted the
`NEWLINE` and `continue`d, so a rule such as `on NEWLINE -> set-mode beg`
parsed and validated but never fired, and the next line started in whatever
mode the previous line ended in. Found by LANG84 Ruby R0: Ruby's lexer returns
to EXPR_BEG at every line start, so `?a` / `:sym` at the start of a line after
a line ending in a value lexed differently from the real Ruby lexer.

- **Identical semantics to declared tokens:** first matching rule wins,
  `in MODE` guards apply, and `set-mode` / `push` / `pop` / `enable-skip` /
  `disable-skip` all work; the new mode governs the next match.
- **Byte-identical for existing grammars:** a rule fires only if it names
  `NEWLINE`, and `apply_transitions` still early-returns on an empty table.
  Audit: only `cobol.tokens` and `es2025.tokens` in `code/grammars` declare
  `transitions:`; neither names `NEWLINE` nor aliases a pattern to it, and both
  skip `\n` as whitespace, so they never emit a `NEWLINE` at all.
- **Deliberately unchanged:** the built-in `NEWLINE` is still not passed to an
  F04 `on_token` callback, does not update `last_emitted_token`, and does not
  touch bracket depths. Indentation and layout modes are unaffected
  (transitions remain a no-op there). `set_on_token` docs now say so.
- Nine new tests (`f10_newline_*`, `f10_table_without_newline_rule_*`): set-mode
  reset, `in MODE` guard, NEWLINE popping and pushing a region, a table without
  a NEWLINE rule keeping the mode across lines, a newline-eating skip pattern
  suppressing the rule, a NEWLINE emitted while skip is disabled firing a
  multi-action rule, coexistence with a callback, and reset to `start_mode`.
  141 lexer tests pass.
- F10 spec amended (Rules, interpreter semantics, testing); LANG84 R0 note
  updated. The Python, Ruby, TypeScript, Go, Elixir and Lua lexer ports still
  skip the table for `NEWLINE` (parity follow-up).
- The two mosaic `Cargo.lock` files that record this path dependency's
  version are updated to 0.8.0.

## [Unreleased] — 2026-10-07 — CV04a exact lexical range capture

- Add repository-owned read-only source-bound snapshots and Token/Trivia/EOF
  descriptors captured by the actual standard match/skip cursor.
- Preserve ordinary Token values, CVs, locations, ASI flags and other dispatch
  paths. Capture rejects synthesis/hooks/reuse and zero-width matches explicitly.
- Provide separate zero-based UTF8/scalar/UTF16 coordinates with ECMAScript line
  terminators and CRLF handling, plus bounded monotonic detached validation.
- Admit finite source/piece/descriptor-capacity/work limits before additional
  ownership; failed capture returns no partial snapshot. No dependencies added.
- Detached structural validation is not grammar recognition/content authenticity;
  compiler source inventory, source-root/leaf reuse and output joins follow later.

## [0.7.0] — 2026-06-29 — `Token` carries an optional correlation-vector id (CLOC27 P1)

`Token` gains a `pub cv: Option<String>` field — the correlation-vector id of
the source token, defaulting to `None`. This is the first slice of CLOC27
(per-fold CV provenance): the CV-aware tokenizer will populate it so the id can
ride the token through the parser into the typed AST, where the bridge stamps it
onto leaf literals — letting an optimizer fold trace its output back to source
bytes.

No behaviour change: every construction site sets `cv: None`, so a token with no
id behaves exactly as before, and nothing reads the field yet. The id is a plain
`String` (not the `CvId` alias) so this low-level crate takes on no dependency on
`correlation-vector`. All 131 lexer tests pass unchanged.

## [0.6.0] — 2026-06-21 — `GrammarLexer` sets `TOKEN_PRECEDED_BY_NEWLINE`

`GrammarLexer` now sets the `TOKEN_PRECEDED_BY_NEWLINE` flag on a token when a
line terminator (`\n`/`\r`/U+2028/U+2029) was consumed **as trivia** before it.
Previously the flag constant existed but was never populated.

- Detection lives in `try_skip` (the trivia consumer): a new
  `newline_before_next` field is set when skipped text contains a line
  terminator, then read into the next token's flags and cleared.
- **Correct across multi-line tokens by construction:** a newline *inside* a
  string or template literal is consumed by token matching, not `try_skip`, so
  it never trips the flag — the token *after* a multi-line template is only
  flagged if there is a real line break between them. (This avoids the
  start-line-arithmetic pitfall, where a multi-line predecessor's lower start
  line would falsely imply an intervening newline.)
- **Purely additive:** the flag is OR-ed alongside the existing
  `TOKEN_CONTEXT_KEYWORD`; nothing in the tree read this flag before, so no
  existing parser behaviour changes. Enables automatic semicolon insertion
  (JavaScript) and is available to any ASI-bearing language (Go, …).

## [0.5.0] — 2026-06-15 — gap-044b: template literal depth tracking

### Fixed
- `GrammarLexer` now correctly lexes template literal substitutions containing
  non-identifier expressions such as `${obj.name}`, `${a + b}`, `${f()}`,
  `${{a:1}}`, and `${x ? y : z}`.  Previously, any F10 flat-mode transition
  firing inside the substitution (e.g. `on NAME -> set-mode div`) silently
  overwrote the active group to "div" or "default", losing the template context.
  A subsequent `}` was then consumed as RBRACE instead of TEMPLATE_TAIL,
  producing a spurious `LexerError: Unexpected sequence '}'`.

### Implementation
- Added `template_entry_depths: Vec<usize>` field to `GrammarLexer`.  Each
  `TEMPLATE_HEAD` or `TEMPLATE_MIDDLE` token pushes the current brace depth;
  `TEMPLATE_TAIL` pops it.  Across the main loop, whenever a `}` is about to
  be matched at a depth that equals the recorded template-entry depth, the
  active group is temporarily overridden: "div" → "template_div", "default" →
  "template".  This ensures TEMPLATE_TAIL / TEMPLATE_MIDDLE patterns take
  priority over RBRACE for the closing `}` of each substitution, regardless of
  any flat-mode transitions that fired inside the expression.
- Nested templates are handled correctly: each `${` adds one entry; the
  innermost closes first.  Nested braces inside the expression (object
  literals, arrow function bodies) are not misidentified because the depth
  guard fires only at the exact entry depth.

## [Unreleased] — F10 declarative lexer mode transitions

### Added
- `GrammarLexer` now interprets the declarative mode transition table on a
  `TokenGrammar` (F10). After each token is emitted it consults the table and
  may `set-mode` (flat toggle of the active group), `push`/`pop` (F04 nested
  regions), or toggle skip — enabling context-sensitive lexing (JavaScript
  regex-vs-division, template substitutions) without a hand-written `on-token`
  callback. New `apply_transitions` + `transition_key`; start mode from
  `grammar.start_mode`.
- **Flat-mode inheritance**: a group reached via `set-mode` inherits the
  default group's patterns (own patterns take priority), so a JS `div` mode can
  override `SLASH`/`SLASH_EQUALS` ahead of `REGEX` without duplicating the
  grammar. `push` targets stay exclusive (F04 region semantics). Derived
  automatically from the transition table.

### Notes
- Fully backward compatible: empty transition table ⇒ identical token stream
  (early-return). Verified by the existing suite + 7 new F10 tests.

## [0.4.0] — 2026-05-14 — LANG51 string escape improvements

### Changed

- `process_escapes` in `grammar_lexer.rs` now handles `\r` (carriage return)
  and `\'` (single-quote) escape sequences in addition to the existing
  `\n`, `\t`, `\\`, `\"` set.  Unknown sequences still pass through unchanged
  (the character after `\` is emitted as-is).

  This is a non-breaking change: no existing grammar or token type was relying
  on `\r` / `\'` being passed through literally; they were simply under-specified.

## [0.3.0] - 2026-04-04

### Added
- Token flag constants: `TOKEN_PRECEDED_BY_NEWLINE` (bit 0) and
  `TOKEN_CONTEXT_KEYWORD` (bit 1) for bitmask metadata on tokens.
- `Token.flags: Option<u32>` field — optional bitmask carrying metadata
  that is neither type nor value but affects downstream interpretation
  (e.g., automatic semicolon insertion, context-sensitive keywords).
- `BracketDepths` struct and `BracketKind` enum for per-type bracket
  nesting depth tracking (`()`, `[]`, `{}`). The lexer updates depths
  after each token emission; callbacks access them via `LexerContext`.
- `LexerContext` extensions:
  - `previous_token()` — lookbehind: the most recently emitted token.
  - `bracket_depth(kind)` / `total_bracket_depth()` — bracket nesting.
  - `preceded_by_newline()` — true if a line break appeared between the
    previous token and the current token.
- `GrammarLexer` extensions:
  - `last_emitted_token` field — tracks the most recently emitted token.
  - `bracket_depths` field — per-type nesting counters.
  - `context_keyword_set` field — set of context-sensitive keywords from
    the grammar's `context_keywords:` section. NAME tokens matching this
    set are emitted with the `TOKEN_CONTEXT_KEYWORD` flag.

## [0.2.0] - 2026-03-21

### Added
- `LexerContext` struct — callback interface for controlling the lexer during
  tokenization. Provides methods for group stack manipulation (`push_group`,
  `pop_group`, `active_group`, `group_stack_depth`), token injection (`emit`),
  token suppression (`suppress`), source peeking (`peek`, `peek_str`), and
  skip pattern toggling (`set_skip_enabled`).
- `ContextAction` enum — deferred mutation type (`Push`, `Pop`, `Emit`,
  `Suppress`, `SetSkipEnabled`) that satisfies the borrow checker by collecting
  actions during the callback and applying them afterward.
- `OnTokenCallback` type alias for `Box<dyn FnMut(&Token, &mut LexerContext)>`.
- `GrammarLexer::set_on_token()` — register an optional callback that fires
  after each token match (not for skip matches, emitted tokens, or EOF).
- Pattern group support in `GrammarLexer`:
  - `group_patterns` HashMap — compiled patterns per group ("default" + named groups).
  - `group_stack` — stackable group transitions, bottom is always "default".
  - `try_match_token_in_group()` — match against a specific group's patterns.
  - `skip_enabled` flag — togglable by callback for significant-whitespace groups.
  - Group stack and skip_enabled reset between `tokenize()` calls.
- 24 new tests covering LexerContext unit behavior, pattern group switching
  (push/pop, nested tags, attributes), token suppression, synthetic token
  emission, suppress+emit replacement, skip toggling, backward compatibility,
  callback clearing, and group stack reset.

## [0.1.0] - 2026-03-19

### Added
- `token` module with `TokenType` enum (23 variants), `Token` struct, and `LexerError` type.
- `tokenizer` module — hand-written character-by-character Python lexer with:
  - Configurable keyword set for keyword promotion (NAME -> KEYWORD).
  - String literal support with escape sequence processing (\n, \t, \\, \").
  - Lookahead for multi-character operators (= vs ==).
  - Single-character token lookup table for operators and delimiters.
  - Line and column position tracking for error messages.
  - Comprehensive error reporting for unexpected characters and unterminated strings.
- `grammar_lexer` module — grammar-driven universal lexer with:
  - Accepts a `TokenGrammar` from the `grammar-tools` crate.
  - Compiles grammar patterns into anchored regexes at construction time.
  - First-match-wins semantics matching the grammar's definition order.
  - Keyword promotion from NAME to KEYWORD using the grammar's keyword list.
  - String escape processing matching the hand-written lexer's behavior.
  - Consistency tests verifying identical output between both lexer implementations.
