package lexer

// grammar_lexer_f12.go — resumable, one-token-at-a-time lexing (F12 phase 1)
// ==========================================================================
//
// Tokenize lexes the whole file before the parser starts, so a wrong first
// guess about a context-dependent token (is `/` a regex or a division?) is
// baked into the stream. F12 (code/specs/F12-parser-driven-lexical-goals.md)
// lets the parser correct it: its token source records a snapshot before a
// token, and when the grammar expects a different reading it restores that
// snapshot and lexes one token in another mode. The pieces:
//
//	Snapshot()              every bit of state the next token depends on
//	Restore(s)              go back to it
//	NextTokenInMode(mode)   lex exactly one token; a non-empty mode replaces
//	                        the active group for that token only
//	Offset()                the byte offset of the cursor
//
//	source   a / b / c
//	         ^ s := Snapshot(); NextTokenInMode("")      -> NAME a
//	           ^ t := Snapshot(); NextTokenInMode("")    -> REGEX "/ b /" (guess)
//	         Restore(t); NextTokenInMode("div")          -> SLASH "/"
//
// Each call runs standardStep, the very code Tokenize loops over, until a
// token comes out, so pulling tokens until EOF gives exactly Tokenize's
// tokens, flags and all. The one difference is what a step that matches
// nothing means. Tokenize fails; here the text becomes a LEX_ERROR token
// (one character, or a whole reserved word), because a wrong guess can run
// into text that only lexes under the right reading: `/'/` read as division
// opens a string that never closes. The parser fails only if it needs that
// token, and no grammar element ever consumes one (see the parser package).
//
// # A LEX_ERROR ends the stream
//
// Every later call, in any mode, returns EOF at the position just after the
// LEX_ERROR, without scanning, until a Restore:
//
//	' \ ' \ ' \ …      LEX_ERROR "'"   EOF   EOF   EOF …
//
// Nothing after a LEX_ERROR is reachable without a restore (no rule can
// consume one). Lexing on would also be quadratic: in `'\'\'\…` every failed
// string attempt scans to the end of the source, and each LEX_ERROR moves on
// by only one character. The stopped state is part of the snapshot: a
// snapshot taken after the error restores it, one taken before clears it.
//
// # Errors roll back
//
// An error that is not about unmatched text (an unknown mode, a refusal
// below, a rule that matched the empty string) is never deferred, and it
// leaves the lexer exactly as it was before the call, so asking again gives
// the same error rather than the token after the failure.
//
// # Snapshots are O(1)
//
// A parser may keep one snapshot per token, so a snapshot must not copy
// anything that grows with the input. The group stack is persistent
// (mode_stack.go): a snapshot holds a pointer to its top node and shares
// every node with the lexer and with other snapshots. Everything else is a
// fixed-size value. A LexerSnapshot is a plain struct whose fields are all
// unexported and that no method changes, so once taken it cannot be altered;
// at most a holder can overwrite a whole variable with another snapshot (or
// the zero value, which every lexer refuses).
//
// # Standard mode only
//
// Indentation and layout modes, on-token callbacks and post-tokenize hooks
// work on the whole stream (INDENT/DEDENT bookkeeping, a layout post-pass,
// callbacks that emit, suppress and look behind, hooks that rewrite the
// token list), so these methods refuse them rather than lex differently from
// Tokenize. The check runs on every call, because a callback or hook can be
// registered after lexing started. One lexer lexes one way: once this API
// has started, Tokenize refuses, and after Tokenize this API refuses.
// Pre-tokenize hooks run once, on the first call.
//
// The compiled fast paths (Compiled.Tokenize, Compiled.TokenizeInto) are
// untouched: they never start this API, and they share standardStep with it.
//
// There is no token cap, as Tokenize has none: each call either consumes at
// least one byte or returns EOF. A rule or skip pattern that matches the
// empty string is reported as an error, never looped on.

import (
	"errors"
	"fmt"
	"unicode/utf8"
)

// LexErrorTypeName is the TypeName of the token NextTokenInMode returns for
// text it cannot lex: a character no rule of the active group matches, or a
// whole reserved word. Its Type is TokenLexError and its Value the raw text.
//
// No consumer may treat it as a real token. The parser package's
// GrammarParser refuses it in every token reference (even one spelled
// LEX_ERROR) and every literal, so a parse fails only if it actually needs
// that text. The lexer returns EOF after it until a Restore.
const LexErrorTypeName = "LEX_ERROR"

// Errors of the F12 API. Each is returned as is, or wrapped with %w (so
// errors.Is matches) when a detail such as the mode's name follows.
var (
	// ErrIncrementalUnsupported: the lexer is configured for whole-stream
	// processing (indentation or layout mode, an on-token callback, or
	// post-tokenize hooks), which one-token-at-a-time lexing cannot reproduce
	// exactly.
	ErrIncrementalUnsupported = errors.New(
		"lexer: NextTokenInMode/Snapshot/Restore support the standard lexer only: " +
			"indentation and layout modes, on-token callbacks and post-tokenize hooks need Tokenize")

	// ErrIncrementalAfterTokenize: Tokenize already ran on this lexer.
	ErrIncrementalAfterTokenize = errors.New(
		"lexer: NextTokenInMode/Snapshot/Restore: this lexer already ran Tokenize")

	// ErrTokenizeAfterIncremental: Tokenize was called after the
	// one-token-at-a-time API started on this lexer. (GrammarLexer.Tokenize
	// panics with this text, as it does for every error.)
	ErrTokenizeAfterIncremental = errors.New(
		"lexer: Tokenize: this lexer is already lexing one token at a time")

	// ErrForeignSnapshot: Restore was given a snapshot this lexer did not
	// issue (another lexer's, so positions in another source, or the zero
	// value).
	ErrForeignSnapshot = errors.New("lexer: Restore: the snapshot was not issued by this lexer")

	// ErrUnknownMode: NextTokenInMode was given a mode the grammar does not
	// define. The mode's name follows, quoted.
	ErrUnknownMode = errors.New("lexer: NextTokenInMode: unknown lexer mode")
)

// LexerSnapshot is everything the next token depends on, recorded by
// GrammarLexer.Snapshot and handed back to GrammarLexer.Restore:
//
//	cursor        pos, line, column
//	modes         the group stack (a shared persistent node), skipEnabled
//	lookbehind    lastEmitted, hasLast, bracket depths
//	stream end    stopped (a LEX_ERROR ended the stream)
//	owner         the lexer that issued it
//
// It is opaque and immutable: the fields are unexported and only the lexer
// writes them, so a snapshot cannot be forged or edited from outside the
// package. Copying one is O(1) and the copy restores exactly like the
// original. A snapshot keeps its lexer reachable (it names its owner), and
// it is only meaningful to that lexer: positions belong to one source.
type LexerSnapshot struct {
	owner       *GrammarLexer
	pos         int
	line        int
	column      int
	modes       *modeNode
	skipEnabled bool
	lastEmitted Token
	hasLast     bool
	brackets    bracketCounts
	stopped     bool
}

// Offset is the byte offset, in the lexer's working source, at which the
// snapshot was taken (where the next token or trivia starts).
func (s LexerSnapshot) Offset() int { return s.pos }

// NewLexer returns a lexer for source over the compiled grammar. Unlike
// NewGrammarLexer it never panics (a Compiled grammar is already valid), so
// it is the constructor to use for the F12 API.
func (c *Compiled) NewLexer(source string) *GrammarLexer {
	return c.newLexer(source)
}

// Offset is the byte offset of the cursor in the lexer's working source:
// where the next token, or the trivia before it, starts. The working source
// is the text after the pre-tokenize hooks (which the F12 API applies on its
// first call), lowercased when the grammar is case-insensitive.
func (l *GrammarLexer) Offset() int { return l.pos }

// Claim marks the lexer as owned by one parser, for good (F12): it reports
// true the first time it is called and false ever after, so a parser that
// pulls tokens on demand can refuse a lexer another parser already pulls
// from. Two parsers driving one lexer would each move it under the other.
// Claiming changes nothing else: Tokenize, NextTokenInMode, Snapshot and
// Restore work as before. Safe to call from several goroutines; exactly one
// call reports true.
func (l *GrammarLexer) Claim() bool { return l.claimed.CompareAndSwap(false, true) }

// Snapshot records every piece of state the next token depends on (F12).
// Restoring it and lexing again gives the same tokens, because lexing is
// deterministic. O(1) in time and memory.
//
// It fails with the same refusals as NextTokenInMode
// (ErrIncrementalUnsupported, ErrIncrementalAfterTokenize).
func (l *GrammarLexer) Snapshot() (LexerSnapshot, error) {
	if err := l.startIncremental(); err != nil {
		return LexerSnapshot{}, err
	}
	return l.capture(), nil
}

// Restore returns the lexer to a state that Snapshot recorded on this same
// lexer. The snapshot is unchanged and can be restored again. Restoring a
// snapshot taken before a LEX_ERROR lexes on from there; one taken after it
// keeps returning EOF.
//
// It fails, changing nothing, with ErrForeignSnapshot for a snapshot another
// lexer issued (or the zero LexerSnapshot), and with the same refusals as
// NextTokenInMode.
func (l *GrammarLexer) Restore(s LexerSnapshot) error {
	if err := l.startIncremental(); err != nil {
		return err
	}
	if s.owner != l {
		return ErrForeignSnapshot
	}
	l.reinstate(s)
	return nil
}

// NextTokenInMode lexes exactly one token and returns it (F12). At the end of
// the source it returns EOF, and again on every later call.
//
// mode, if not empty, names the group used for this token instead of the
// active one. The F10 transitions then run as usual on the real group
// stack, so the override never leaks into the following tokens. An empty
// mode lexes exactly as Tokenize does.
//
// Text that matches nothing comes back as a token of type TokenLexError
// (TypeName LexErrorTypeName) rather than an error: one character (one UTF-8
// sequence, or one byte if the text is not valid UTF-8), or the whole word
// for a reserved keyword. It is emitted like a token but moves no bracket
// depth and fires no transition. A LEX_ERROR ends the stream: every later
// call, in any mode, returns EOF at the position just after it, until
// Restore.
//
// The first call of this method, Snapshot or Restore applies the
// pre-tokenize hooks, once.
//
// On any error the lexer is left as it was before the call, so the same call
// fails the same way again:
//
//   - ErrIncrementalUnsupported: indentation or layout mode, an on-token
//     callback, or post-tokenize hooks;
//   - ErrIncrementalAfterTokenize: Tokenize already ran;
//   - ErrUnknownMode (wrapped, with the name): mode is not a group of this
//     grammar (checked before the stopped state, so it is never hidden);
//   - a *LexError for a rule or skip pattern that matched the empty string,
//     exactly as Tokenize reports it.
func (l *GrammarLexer) NextTokenInMode(mode string) (Token, error) {
	if err := l.startIncremental(); err != nil {
		return Token{}, err
	}
	var override *ruleTable
	if mode != "" {
		t, ok := l.c.tables[mode]
		if !ok {
			return Token{}, fmt.Errorf("%w %q", ErrUnknownMode, mode)
		}
		override = t
	}
	// A LEX_ERROR ended the stream: EOF where it stopped, scanning nothing.
	if l.stopped {
		return l.eofToken(), nil
	}
	// Fail closed: a failed token must not be stepped over by asking again.
	// The entry state is O(1) to take (see LexerSnapshot).
	entry := l.capture()
	tok, err := l.lexOne(override)
	if err != nil {
		l.reinstate(entry)
		return Token{}, err
	}
	return tok, nil
}

// lexOne is the body of NextTokenInMode: step until a token comes out, a
// step matches nothing, or the source ends.
func (l *GrammarLexer) lexOne(override *ruleTable) (Token, error) {
	for l.pos < len(l.source) {
		out, outcome, reservedLen, err := l.standardStep(override, l.one[:0])
		switch {
		case outcome == stepReserved:
			// The whole word, so its tail never reads as a NAME of its own.
			return l.lexErrorToken(reservedLen), nil
		case err != nil:
			return Token{}, err
		case outcome == stepUnmatched:
			_, size := utf8.DecodeRuneInString(l.source[l.pos:])
			return l.lexErrorToken(size), nil
		case len(out) > 0:
			// Without a callback a step appends at most one token; a step
			// that consumed trivia appends none, so the loop goes on.
			return out[0], nil
		}
	}
	return l.eofToken(), nil
}

// lexErrorToken consumes n bytes as one LEX_ERROR token and ends the stream.
// It becomes the lookbehind token like any emitted token, but it changes no
// bracket depth and fires no transition: it has no meaning to react to.
func (l *GrammarLexer) lexErrorToken(n int) Token {
	tok := Token{
		Type:     TokenLexError,
		Value:    l.source[l.pos : l.pos+n],
		Line:     l.line,
		Column:   l.column,
		TypeName: LexErrorTypeName,
	}
	l.advanceN(n)
	l.lastEmitted, l.hasLast = tok, true
	// The stream ends here; see "A LEX_ERROR ends the stream" above.
	l.stopped = true
	return tok
}

// eofToken is the EOF token at the cursor, exactly as Tokenize builds it.
func (l *GrammarLexer) eofToken() Token {
	return Token{Type: TokenEOF, Value: "", Line: l.line, Column: l.column, TypeName: "EOF"}
}

// capture is the state a snapshot holds. Every field is a fixed-size copy or
// a pointer to an immutable stack node: O(1).
func (l *GrammarLexer) capture() LexerSnapshot {
	return LexerSnapshot{
		owner:       l,
		pos:         l.pos,
		line:        l.line,
		column:      l.column,
		modes:       l.modes,
		skipEnabled: l.skipEnabled,
		lastEmitted: l.lastEmitted,
		hasLast:     l.hasLast,
		brackets:    l.bracketDepths,
		stopped:     l.stopped,
	}
}

// reinstate puts back the state a snapshot holds (its owner already checked).
func (l *GrammarLexer) reinstate(s LexerSnapshot) {
	l.pos = s.pos
	l.line = s.line
	l.column = s.column
	l.modes = s.modes
	l.skipEnabled = s.skipEnabled
	l.lastEmitted = s.lastEmitted
	l.hasLast = s.hasLast
	l.bracketDepths = s.brackets
	l.stopped = s.stopped
}

// startIncremental refuses whole-stream configurations and, on first use,
// applies the pre-tokenize hooks.
//
// The configuration is checked on every call, because a callback or a
// post-tokenize hook can be registered after lexing started.
func (l *GrammarLexer) startIncremental() error {
	if l.c.indentMode || l.c.layoutMode || l.onToken != nil || len(l.postTokenizeHooks) > 0 {
		return ErrIncrementalUnsupported
	}
	if l.incremental {
		return nil
	}
	if l.tokenized {
		return ErrIncrementalAfterTokenize
	}
	// All hooks or none: they run on a local copy that replaces the source
	// only once every hook has returned (a panicking hook leaves it as it
	// was, and the API not started).
	source := l.source
	for _, hook := range l.preTokenizeHooks {
		source = hook(source)
	}
	l.source = source
	l.incremental = true
	// The source is final now, so what a scan finds at a position can be
	// remembered (grammar_lexer_f12_scan.go).
	l.scans = newScanCache()
	return nil
}
