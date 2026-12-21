# F12 phase 1: `Snapshot`, `Restore`, `NextTokenInMode` and LEX_ERROR

Ports the F12 lexer contract (spec F12 §2, ports track, issue #21952) to the
Go grammar lexer, following the TypeScript T1 reference with its hardening
(#21936) and the Rust port (#21934).

## Added

- `GrammarLexer.NextTokenInMode(mode string) (Token, error)` lexes exactly
  one token. A non-empty `mode` replaces the active group for that token
  only; the F10 transitions then run on the real group stack. An empty mode
  lexes exactly as `Tokenize` does. An unknown mode is `ErrUnknownMode`.
- `GrammarLexer.Snapshot() (LexerSnapshot, error)` and
  `GrammarLexer.Restore(LexerSnapshot) error`. A snapshot records the cursor,
  the group stack, the skip flag, the lookbehind token, the bracket depths
  and whether a LEX_ERROR ended the stream. It is an immutable value
  (unexported fields, no mutators) that names its owning lexer: another
  lexer's snapshot, or the zero value, is `ErrForeignSnapshot`.
  `LexerSnapshot.Offset()` gives its byte offset.
- `GrammarLexer.Offset()`: the cursor's byte offset in the working source.
- `Compiled.NewLexer(source)`: a constructor that cannot panic.
- `TokenLexError` (a new `TokenType`, after `TokenEOF`) and
  `LexErrorTypeName = "LEX_ERROR"`.
- Sentinel errors `ErrIncrementalUnsupported`, `ErrIncrementalAfterTokenize`,
  `ErrTokenizeAfterIncremental`, `ErrForeignSnapshot`, `ErrUnknownMode`.

## Behaviour of the incremental path

- **Deferred errors.** Text that matches nothing becomes one LEX_ERROR token:
  one UTF-8 character (one byte if invalid), or a whole reserved word. It
  moves no bracket depth and fires no transition.
- **A LEX_ERROR ends the stream.** Every later call, in any mode, returns EOF
  just after it without scanning, until a `Restore`. The stopped flag is part
  of the snapshot. 200 KB of `'\` pulls to EOF in about 15 ms; lexing on
  would rescan to the end of the source at every quote.
- **Errors roll back.** Any error (an unknown mode, a refusal, a rule that
  matched the empty string) leaves the lexer exactly as it was.
- **Refusals.** Indentation and layout modes, on-token callbacks and
  post-tokenize hooks are refused on every call (they can be registered
  late). Once the incremental API has started, `GrammarLexer.Tokenize`
  panics with `ErrTokenizeAfterIncremental`; after `Tokenize`, the API is
  `ErrIncrementalAfterTokenize`. Pre-tokenize hooks run once, all or none.

## Changed internals (no behaviour change for `Tokenize`)

- **O(1) snapshots.** The group stack is now a persistent linked list
  (`mode_stack.go`) instead of a slice, so a snapshot shares it rather than
  copying it: 100,000 snapshots at group depth 2,000 cost 14.5 MB, not the
  3.2 GB a copy per snapshot would. Each node caches its group's dispatch
  table (one map lookup per token fewer), and `Compile` builds one shared
  bottom node per group, so a depth-1 F10 set-mode (almost every es2025 and
  strace token) allocates nothing.
- **One scanning step.** The body of `Tokenize`'s standard loop moved into
  `standardStep`, which `NextTokenInMode` also runs, so the two cannot
  drift. `matchToken` additionally reports a reserved word's length.
- The compiled matchers, first-byte dispatch and the DFA are untouched;
  `Compile` gains one call (`buildModeRoots`).

## Verification

- `Tokenize` output: the all-grammar differential against the frozen legacy
  oracle passes; allocations per Tokenize are identical and throughput is
  unchanged within noise (strace-like and real strace per line, es2025, JSON).
- New suites: `f12_incremental_test.go` (23 tests), `f12_alldiff_test.go`
  (every standard-mode grammar under `code/grammars`: 270 grammars, 67k
  inputs, 45k random-restore runs), `mode_stack_test.go` (3), and
  `f12_bench_test.go`. New code is 100% covered; the suites pass `-race`.
- Fourteen negative controls (dropping the stopped flag from the snapshot,
  skipping the rollback, not stopping at a LEX_ERROR, copying the stack,
  editing a shared node, accepting foreign snapshots or unknown modes, ...)
  each make a guarding test fail.
