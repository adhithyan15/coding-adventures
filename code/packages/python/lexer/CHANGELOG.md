# Changelog

All notable changes to the lexer package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased] — F12 phase 2: the scan cache (#21952)

### Added
- The F12 scan cache on the one-token-at-a-time path (spec F12 §3 and §7),
  ported from the Go port (#22263, `grammar_lexer_f12_scan.go`). Which
  pattern matches at a position, and its text, is remembered by
  **(position, pattern group)**; skip and error-pattern scans by position.
  An unknown group scans the default patterns, so it is filed under
  `default` and no name bypasses the cache. Keyword and reserved-word
  resolution, quote stripping, flags, bracket depths, transitions and
  line/column still run for every token, so a cached scan gives exactly the
  token a fresh one would, errors included. The cache is a pure function of
  the (hooked) source, so it survives `restore()`; it is built when the
  incremental API starts and never by `tokenize()`.
- `GrammarLexer.scan_count`: the scans the incremental API actually ran.
  Deterministic, so tests assert "never rescans" by counting.
- `tests/test_f12_scan_cache.py`, the Go suite case by case: 50 rounds of
  rewinding to every token boundary over a 5,000-character failed-quote scan
  run no new scan; one scan per position and mode; an undeclared pushed
  mode shares the default's entries; `tokenize()` builds no cache; empty-match
  errors replay from the cache; error patterns are cached too.

### Why
- The parser's token source charges a token only for the characters it
  consumed. Without the cache, re-lexing after every re-read repeated each
  scan, including scans that read to the end of the input and fail, so a
  parse could go quadratic under every limit the parser keeps.

### Not in scope
- Charging a scan for the characters it examined beyond its token (F13,
  issue #21944).

## [Unreleased] — F12 phase 1: resumable lexing (#21952)

### Added
- `GrammarLexer.next_token(mode=None)`, `snapshot()`, `restore(snapshot)` and
  the `offset` property: the lexer half of F12 (parser-driven lexical goals),
  the Python row of the ports track. Mirrors the Go (#22166) and TypeScript
  (#21898) ports.
  - `next_token(mode)` lexes exactly one token; a named mode replaces the
    active group for that token only, then the F10 transitions run on the
    real group stack. An unknown mode raises `UnknownLexerModeError` (a
    `ValueError`); a mode that is not a string raises `TypeError`.
  - `LexerSnapshot` is opaque and immutable (it cannot be constructed,
    assigned, deleted or pickled; copying returns the same object) and
    records the lexer that issued it. `restore()` refuses anything else with
    `ForeignSnapshotError`, checked by exact type so a spoofed `__class__`
    does not pass.
    The owner check runs before the API starts, so a refused snapshot runs no
    pre-tokenize hook and leaves `tokenize()` usable.
  - `add_pre_tokenize()` after the API has started raises
    `HookAfterIncrementalError`: the hooks have already run, so a late one
    would be silently skipped (a redaction hook, say), and the lexer refuses
    it instead.
  - Deferred errors: text that matches nothing becomes one token of type
    `LEX_ERROR` (`LEX_ERROR_TYPE_NAME`, a string type): one code point, or a
    whole reserved word. It moves no bracket depth and fires no transition.
  - A `LEX_ERROR` ends the stream: every later call returns EOF just after
    it without scanning, until a restore. The stopped flag is part of the
    snapshot.
  - Any error rolls the lexer back to its state on entry, including errors
    raised after the cursor moved. A pattern that matches the empty string
    raises `LexerError` on this path instead of returning the same token
    forever.
  - Refusals (`IncrementalLexingUnsupportedError`): indentation mode, layout
    mode, on-token callbacks and post-tokenize hooks, checked on every call.
    `tokenize()` and the incremental API exclude each other on one lexer
    (`TokenizeAfterIncrementalError`, `IncrementalAfterTokenizeError`).
    Pre-tokenize hooks run once, all or none, on the first call; a refused
    first call runs none.
  - All new errors derive from `IncrementalLexingError`; everything new is
    exported from `lexer`.

### Changed
- The group stack is now a persistent, structure-sharing linked list
  (`_ModeNode`), so a snapshot is O(1) however deep the stack. Depth-1
  frames are cached per group, so a `set-mode` at depth 1 allocates nothing.
  `LexerContext.active_group()` and `group_stack_depth()` read it.
- `_tokenize_standard`'s loop body moved into `_standard_step`, which
  `tokenize()` and `next_token()` both run, so they cannot drift.
  `_try_match_token_in_group` is split into `_patterns_for_group`,
  `_first_match` and `_build_token`, and the reserved-word check into
  `_is_reserved` / `_reserved_error`, so a step can report a reserved word
  instead of raising. `tokenize()` output and errors are unchanged.
- Formatting only: the nine pre-existing over-long lines in
  `grammar_lexer.py` are wrapped, so the file passes `ruff check`.

### Tests
- `tests/test_f12_alldiff.py`: a frozen copy of the pre-F12 lexer
  (`tests/_legacy_grammar_lexer.py`) is the oracle. Over every grammar under
  `code/grammars` that Python's grammar tools and `re` accept (299 grammars:
  273 standard, 26 indentation/layout), `tokenize()` must be byte-identical
  and pulling `next_token()` must match it (or end in one `LEX_ERROR` and
  EOF where it raises), with random restores. Inputs come from the grammar
  corpora, string literals in the Python `*-lexer` test suites, each
  grammar's literals and keywords, and seeded mutations (including control
  and Unicode whitespace): 98,660 inputs (86,864 pulled) and 28,989 restore
  runs by default (about 20 s); 482,166 inputs with
  `LEXER_F12_FULL_DIFF=1`. Callback (push, pop at the floor, emit,
  suppress, skip toggles, context queries), error-pattern, hook,
  indentation and layout `tokenize()` paths are compared with the oracle
  too.
- `tests/test_f12_incremental.py`: equivalence, snapshot/restore
  determinism, mode-override containment, the stopped stream, rollback,
  O(1) snapshots (20,000 snapshots at group depth 2,001 share one frame),
  and every refusal.

## [Unreleased]

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [Unreleased] — F10 declarative lexer mode transitions

### Added
- `GrammarLexer` now interprets the declarative mode-transition table on a
  `TokenGrammar` (F10), the Python port of the Rust `grammar_lexer.rs`
  interpreter. After each token is emitted it consults the table and may
  `set-mode` (flat toggle of the active group), `push`/`pop` (F04 nested
  regions), or toggle skip — enabling context-sensitive lexing
  (JavaScript regex-vs-division, template substitutions) without a
  hand-written `on-token` callback. New `_apply_transitions` +
  `_transition_key`; start mode read from `grammar.start_mode`.
- **Flat-mode inheritance**: a group reached via `set-mode` inherits the
  default group's patterns (its own patterns take priority), so a JS `div`
  mode can override `SLASH`/`SLASH_EQUALS` ahead of `REGEX` without
  duplicating the grammar. `push` targets stay exclusive (F04 region
  semantics). Derived automatically from the transition table
  (`_inheriting_modes`).

### Notes
- Fully backward compatible: a grammar with no `transitions:` table yields
  an identical token stream (every F10 helper early-returns / stays inert).
  Verified by the existing suite + 7 new F10 tests. Mirrors the Rust port
  (PR #5663); the grammar-tools data model (`ModeTransition` /
  `TransitionAction`) landed in PR #5668.

## [0.3.1] - 2026-03-31

### Fixed
- **STRING case preservation in case-insensitive mode**: When a grammar uses
  `# @case_insensitive true`, the lexer lowercases the source for pattern
  matching. Previously this also lowercased STRING token values — `'Ada'`
  would tokenize as `STRING("ada")` instead of `STRING("Ada")`. The fix
  preserves the original source separately (`_original_source`) and uses
  it when extracting string literal bodies, so case in string content is
  always preserved regardless of the grammar's case-sensitivity setting.

## [0.3.0] - 2026-03-21

### Added
- **Pattern group support**: The lexer now supports named pattern groups from
  `.tokens` files (`group NAME:` sections). When groups are defined, the lexer
  uses a group stack to determine which patterns to try at each position.
- **On-token callback hooks**: Register a callback via `set_on_token()` that
  fires on every token match. The callback receives a `LexerContext` for
  controlling group transitions, token emission, and skip processing.
- **LexerContext API**: New class providing `push_group()`, `pop_group()`,
  `emit()`, `suppress()`, `peek()`, `peek_str()`, `set_skip_enabled()`,
  `active_group()`, and `group_stack_depth()` methods for callback use.
- Exported `LexerContext` from the package's public API.

## [0.2.0] - 2026-03-20

### Added
- **Configurable escape processing**: When `escape_mode == "none"` in the
  token grammar, string tokens have quotes stripped but escape sequences
  are preserved raw (needed for CSS hex escapes like `\26`)
- **Error token fallback**: When no normal token matches, the lexer tries
  error patterns from the `errors:` section before raising `LexerError`.
  Error tokens allow graceful degradation for malformed input.

## [0.1.0] - 2026-03-20

### Added
- Initial package scaffolding with pyproject.toml, src layout, and test structure
