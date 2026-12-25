package parser

// token_source.go — tokens on demand, re-readable in another lexer mode (F12)
// ===========================================================================
//
// The classic pipeline lexes the whole file, then parses the token slice.
// That forces the lexer to guess, before the parser has seen anything, how to
// read tokens whose meaning depends on the grammar's position. In ECMAScript
// `/` after `)` is usually division, but in
//
//	if (ok) /re/.test(s)
//
// it starts a regular expression. F12 lets the parser correct the guess: a
// token source hands the parser one token at a time, and when the grammar
// expects a token the guess did not produce, the parser asks the source to
// read that token again in another lexer mode
// (code/specs/F12-parser-driven-lexical-goals.md §3).
//
// # The model
//
// The token stream is a pure function of the source text and an OVERRIDE MAP
// from token index to lexer mode:
//
//	token[i] = lex one token from the state after token[i-1],
//	           in mode override[i] (or the active mode when unset)
//
// The parser's token slice is only a cache of that function, filled lazily
// as the parser reads. Re-reading token i in mode M is:
//
//  1. set override[i] = M and drop the overrides after i (they named tokens
//     of the old stream, which no longer exists);
//  2. rewind the lexer to its state before token i;
//  3. drop the cached tokens from i on; they refill lazily.
//
// Undoing a re-read puts the old override entries back and does 2 and 3
// again. Lexing is deterministic, so the old tokens come back exactly and are
// never stored: an undo record holds only override entries.
//
//	tokens     a  /b/  c  EOF          override {}
//	relex 1    a  /    b  /  c  EOF    override {1: div}
//	undo       a  /b/  c  EOF          override {}
//
// # Where the stream ends
//
// The stream ends at the first EOF or LEX_ERROR. Text the lexer cannot read
// becomes a LEX_ERROR token, and the lexer then answers EOF forever (F12
// phase 1). That EOF is not the end of the input, so this source never hands
// it out: the LEX_ERROR is the last token, and no grammar element consumes
// it, so a parse can never finish on the stopped EOF.
//
// # Memory and work
//
// Rewinding needs the lexer's state from before token i. Snapshots are kept
// only for tokens that may be re-read (a kind named in some rule's `from`
// list) and for tokens that already were. Each reading of such a token is
// cached by mode, with the lexer state after it (the READING CACHE), so
// retrying a position never redoes the lexer's work there: a megabyte of
// whitespace before the token is skipped once. Everything the source does
// that grows with the input is counted in workCount, for the parser's work
// budget: each token lexed costs one plus the bytes it consumed, each reading
// reused one, each override entry moved one.
//
// The relex tables (relex_tables.go) and the reading cache are hashed, so
// the work the source does per token does not grow with the size of the
// `relex:` section or with the number of modes already tried at a token:
// that work is never charged, so it must stay constant (#22360).
//
// # One lexer, one parser
//
// The source is the only thing that may move its lexer. Two ways around
// that once let a parse succeed on a suffix of the input (the Python port's
// security review, #22360):
//
//   - a lexer already partway through its input, for instance left there by
//     an earlier parse that failed; and
//   - a lexer moved by someone else between tokens.
//
// NewGrammarParserWithLexer refuses the first (ErrLexerInUse): the lexer's
// offset must be 0, and the parser claims it (ResumableLexer.Claim), so no
// second parser can take it. The claim does not stop the caller, who still
// holds the lexer, so the source also tracks where the lexer should be: an
// EXPECTED OFFSET, 0 at the start, the token's end after each token lexed,
// and the saved offset whenever it restores a state (every saved state is
// kept with its offset). Before it lexes or saves a state it checks the
// lexer is there, and fails the parse (ErrLexerFailed, wrapping
// ErrLexerMoved) when it is not. The check is by offset: a state moved and
// put back to the same offset is not detected, and needs no detecting,
// since every token is re-lexed from a state the source restored itself.

import (
	"errors"
	"fmt"
	"sort"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// ResumableLexer is the lexer contract a lazy GrammarParser needs (F12): a
// narrow interface, so the parser never depends on a concrete lexer and tests
// can inject anything else. *lexer.GrammarLexer satisfies it with
// S = lexer.LexerSnapshot.
type ResumableLexer[S any] interface {
	// Snapshot records everything the next token depends on.
	Snapshot() (S, error)
	// Restore returns to a state Snapshot produced.
	Restore(S) error
	// NextTokenInMode lexes one token, in mode instead of the active one when
	// mode is not empty.
	NextTokenInMode(mode string) (lexer.Token, error)
	// Offset is the source position the next token starts from (bytes for
	// GrammarLexer). Lexing must not move it backwards: the token source
	// charges each token by how far it moved.
	//
	// That charge is the true cost only if lexing a token after a Restore
	// does no more hidden work than lexing it the first time did. A regular
	// expression can read far past what it matches, and the parser re-lexes
	// the tokens after every re-read, so an implementation must not repeat
	// such scans on a rewind: GrammarLexer caches each scan's outcome by
	// position and pattern list (its ScanCount reports the scans run).
	Offset() int
	// Claim marks the lexer as owned by one parser, for good: it reports
	// true the first time it is called and false ever after. A parser
	// refuses a lexer it cannot claim, so two parsers never share one lexer
	// (see "One lexer, one parser" below).
	Claim() bool
}

// ErrOffsetBackwards is the lexer failure reported when a ResumableLexer's
// Offset moves backwards while lexing, which would break the work accounting.
var ErrOffsetBackwards = errors.New("ResumableLexer.Offset moved backwards while lexing")

// ErrLexerMoved is the lexer failure reported when the lexer is not at the
// offset where the token source left it: something else moved it.
var ErrLexerMoved = errors.New("the lexer is not where the parser left it; something else moved it")

// errNoSnapshot is a broken internal invariant (a rewind with no recorded
// state); it fails the parse closed rather than guessing.
var errNoSnapshot = errors.New("relex: no lexer state before the token")

// override is one entry of the override map: token index -> lexer mode.
type override struct {
	index int
	mode  string
}

// relexUndo is what undoing one accepted re-read needs: the index and the
// overrides that were live at or after it.
type relexUndo struct {
	index int
	saved []override
}

// tokenSource hands a lazy parser its tokens. The parser owns the token
// slice (buf) and passes it in; only these methods change its length.
type tokenSource interface {
	// fill lexes until *buf holds index or the stream has ended.
	fill(buf *[]lexer.Token, index int)
	// peekAt is what relexAt would produce at index, changing nothing;
	// false if index cannot be re-read.
	peekAt(buf *[]lexer.Token, index int, mode string) (lexer.Token, bool)
	// relexAt reads token index again in mode; later tokens refill lazily.
	relexAt(buf *[]lexer.Token, index int, mode string) (relexUndo, bool)
	// undo undoes a relexAt. Records must be undone newest first.
	undo(buf *[]lexer.Token, u relexUndo)
	// relexableCount is the number of distinct token indexes seen whose kind
	// may be re-read (it sizes the attempt cap).
	relexableCount() int
	// tokensSeen is one past the highest token index ever lexed, and
	// charsSeen the furthest source offset lexed (they size the budget).
	tokensSeen() int
	charsSeen() int
	// workCount is the work so far: tokens lexed plus the bytes they
	// consumed, readings reused and override entries moved.
	workCount() int64
	// failure is the first lexer error, if any. Sticky: the parse must fail.
	failure() error
}

// relexKind is a token kind some relex rule may re-read, pre-resolved for
// tokenHasType.
type relexKind struct {
	name string
	typ  lexer.TokenType
}

// reading is one cached reading of a token: the token, and the lexer state
// after it with its offset. The cache keys it by the mode it was lexed in
// ("" for none).
type reading[S any] struct {
	tok   lexer.Token
	after S
	at    int
}

// snapSlot is the lexer state before a token, with its offset, when one was
// kept.
type snapSlot[S any] struct {
	ok    bool
	state S
	at    int
}

// lexerTokenSource is the tokenSource that lexes lazily with a
// ResumableLexer.
type lexerTokenSource[S any] struct {
	lx        ResumableLexer[S]
	relexable kindSet
	// snapshots[i] is the state before token i, for tokens that may be
	// re-read (or were).
	snapshots []snapSlot[S]
	// overrides is the override map sorted by index, so "the overrides from
	// i on" is a binary search and a truncation, not a scan.
	overrides []override
	// readings[i] are the readings already lexed at index i, keyed by mode
	// (one lookup however many modes were tried). A reading depends only on
	// the state before i, which changes only when an override before i
	// does, so they survive a truncation at i.
	readings []map[string]reading[S]
	// expected is the offset the lexer must be at: where this source left
	// it (see "One lexer, one parser").
	expected int
	// terminal is the index of the token that ends the stream (EOF or
	// LEX_ERROR), or -1 while it has not been lexed.
	terminal      int
	work          int64
	charHigh      int
	highWater     int
	relexableSeen int
	failed        error
}

// newLexerTokenSource wraps lx, which must be at the start of its input
// (claimFreshLexer checks that, and claims it). relexable is the set of
// every relex rule's `from` kinds.
func newLexerTokenSource[S any](lx ResumableLexer[S], relexable kindSet) *lexerTokenSource[S] {
	return &lexerTokenSource[S]{lx: lx, relexable: relexable, terminal: -1}
}

// ErrLexerInUse is NewGrammarParserWithLexer's refusal of a lexer that is not
// at the start of its input, or that another parser has already claimed.
var ErrLexerInUse = errors.New("the lexer is in use: a parser needs a fresh lexer of its own, at the start of its input")

// claimFreshLexer checks that lx is at offset 0, then claims it. The offset
// is checked first, so a refused lexer is left unclaimed. A lexer that
// panics is refused too (the parser's API reports errors, never panics).
func claimFreshLexer[S any](lx ResumableLexer[S]) (err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("%w (the lexer panicked: %v)", ErrLexerInUse, r)
		}
	}()
	if lx == nil {
		return fmt.Errorf("%w (no lexer)", ErrLexerInUse)
	}
	if at := lx.Offset(); at != 0 {
		return fmt.Errorf("%w (offset %d)", ErrLexerInUse, at)
	}
	if !lx.Claim() {
		return fmt.Errorf("%w (another parser claimed it)", ErrLexerInUse)
	}
	return nil
}

func (s *lexerTokenSource[S]) isRelexable(t *lexer.Token) bool { return s.relexable.has(t) }

// place is the lexer's offset, which must be where this source left it.
func (s *lexerTokenSource[S]) place() (int, error) {
	at := s.lx.Offset()
	if at != s.expected {
		return at, fmt.Errorf("%w (offset %d, expected %d)", ErrLexerMoved, at, s.expected)
	}
	return at, nil
}

// restore puts the lexer in a saved state whose offset is at.
func (s *lexerTokenSource[S]) restore(state S, at int) error {
	if err := s.lx.Restore(state); err != nil {
		return err
	}
	s.expected = at
	return nil
}

// lex lexes token at in mode from the lexer's current state, which must be
// the state before token at. A cached reading costs one unit; lexing costs
// one unit plus the bytes consumed.
func (s *lexerTokenSource[S]) lex(at int, mode string, cache bool) (lexer.Token, error) {
	if at < len(s.readings) {
		if r, ok := s.readings[at][mode]; ok { // (a nil map reads as empty)
			if err := s.restore(r.after, r.at); err != nil {
				return lexer.Token{}, err
			}
			s.work++
			return r.tok, nil
		}
	}
	start, err := s.place()
	if err != nil {
		return lexer.Token{}, err
	}
	tok, err := s.lx.NextTokenInMode(mode)
	if err != nil {
		return lexer.Token{}, err
	}
	end := s.lx.Offset()
	if end < start {
		return lexer.Token{}, &lexer.LexError{Line: tok.Line, Column: tok.Column, Message: ErrOffsetBackwards.Error()}
	}
	s.expected = end
	// Charged by bytes consumed. A scan that read further and failed is not
	// visible here; GrammarLexer's scan cache makes it a one-off per
	// position and pattern list, so re-lexing stays this cheap. (Charging
	// the bytes a failed scan examined is spec F13.)
	s.work += 1 + int64(end-start)
	if end > s.charHigh {
		s.charHigh = end
	}
	if cache || s.isRelexable(&tok) {
		after, err := s.lx.Snapshot()
		if err != nil {
			return lexer.Token{}, err
		}
		for len(s.readings) <= at {
			s.readings = append(s.readings, nil)
		}
		if s.readings[at] == nil {
			s.readings[at] = map[string]reading[S]{}
		}
		s.readings[at][mode] = reading[S]{tok, after, end}
	}
	return tok, nil
}

// fail records a lexer failure and ends the stream with a LEX_ERROR
// stand-in, so every later read terminates.
func (s *lexerTokenSource[S]) fail(buf *[]lexer.Token, err error) {
	line, column := 1, 1
	if n := len(*buf); n > 0 {
		line, column = (*buf)[n-1].Line, (*buf)[n-1].Column
	}
	var le *lexer.LexError
	if errors.As(err, &le) {
		line, column = le.Line, le.Column
	}
	if s.failed == nil {
		s.failed = err
	}
	s.terminal = len(*buf)
	*buf = append(*buf, lexer.Token{Type: lexer.TokenLexError, TypeName: lexer.LexErrorTypeName, Line: line, Column: column})
}

// fillOne lexes one more token onto *buf.
func (s *lexerTokenSource[S]) fillOne(buf *[]lexer.Token) error {
	at := len(*buf)
	mode := s.modeAt(at)
	// The state before the token, kept only if it may be re-read: with no
	// relex rules nothing ever is, and the lexer is never asked for one.
	var before S
	beforeAt := s.expected
	if !s.relexable.empty() || mode != "" {
		// The state saved must be the one this source left (checked before
		// saving it, not only before lexing).
		if _, err := s.place(); err != nil {
			return err
		}
		var err error
		if before, err = s.lx.Snapshot(); err != nil {
			return err
		}
	}
	tok, err := s.lex(at, mode, mode != "")
	if err != nil {
		return err
	}
	relexable := s.isRelexable(&tok)
	if relexable || mode != "" { // (so a snapshot was taken above)
		for len(s.snapshots) <= at {
			s.snapshots = append(s.snapshots, snapSlot[S]{})
		}
		s.snapshots[at] = snapSlot[S]{true, before, beforeAt}
	}
	if at >= s.highWater {
		s.highWater = at + 1
		if relexable {
			s.relexableSeen++
		}
	}
	// EOF ends the stream, and so does a LEX_ERROR: what the lexer returns
	// after one is a stopped EOF, not the end of the input.
	if isEOF(&tok) || isLexError(&tok) {
		s.terminal = at
	}
	*buf = append(*buf, tok)
	return nil
}

func (s *lexerTokenSource[S]) fill(buf *[]lexer.Token, index int) {
	for len(*buf) <= index && s.terminal < 0 {
		if err := s.fillOne(buf); err != nil {
			s.fail(buf, err)
		}
	}
}

// snapshotBefore is the state before a token that may be re-read.
func (s *lexerTokenSource[S]) snapshotBefore(buf []lexer.Token, index int) (snapSlot[S], bool) {
	if index < len(buf) && index < len(s.snapshots) && s.snapshots[index].ok {
		return s.snapshots[index], true
	}
	return snapSlot[S]{}, false
}

// truncate rewinds to the state before token index and drops the tokens from
// there on. Readings at index stay valid; those past it do not.
func (s *lexerTokenSource[S]) truncate(buf *[]lexer.Token, index int) {
	s.fill(buf, index)
	before, ok := s.snapshotBefore(*buf, index)
	if !ok {
		s.fail(buf, errNoSnapshot) // only through a broken invariant
		return
	}
	if err := s.restore(before.state, before.at); err != nil {
		s.fail(buf, err)
		return
	}
	*buf = (*buf)[:index]
	if len(s.snapshots) > index {
		s.snapshots = s.snapshots[:index]
	}
	if len(s.readings) > index+1 {
		clear(s.readings[index+1:]) // let the dropped readings be collected
		s.readings = s.readings[:index+1]
	}
	if s.terminal >= index {
		s.terminal = -1
	}
}

// overrideSearch is the position in overrides of the first entry at or
// after index.
func (s *lexerTokenSource[S]) overrideSearch(index int) int {
	return sort.Search(len(s.overrides), func(k int) bool { return s.overrides[k].index >= index })
}

func (s *lexerTokenSource[S]) modeAt(index int) string {
	if k := s.overrideSearch(index); k < len(s.overrides) && s.overrides[k].index == index {
		return s.overrides[k].mode
	}
	return ""
}

// cutOverridesFrom removes and returns the overrides at index and after, in
// order. Charged: uncharged, a walk that tried a re-read at every token below
// n live overrides cost O(n²) (the TypeScript port's fourth review).
func (s *lexerTokenSource[S]) cutOverridesFrom(index int) []override {
	k := s.overrideSearch(index)
	cut := append([]override(nil), s.overrides[k:]...) // a copy: appends reuse the array
	s.overrides = s.overrides[:k]
	s.work += int64(len(cut))
	return cut
}

func (s *lexerTokenSource[S]) peekAt(buf *[]lexer.Token, index int, mode string) (lexer.Token, bool) {
	s.fill(buf, index)
	before, ok := s.snapshotBefore(*buf, index)
	if !ok {
		return lexer.Token{}, false
	}
	// Lex the one token from the state before it, then put the lexer back
	// where filling left it.
	resumeAt, err := s.place()
	var resume S
	if err == nil {
		resume, err = s.lx.Snapshot()
	}
	if err == nil {
		err = s.restore(before.state, before.at)
	}
	var tok lexer.Token
	if err == nil {
		tok, err = s.lex(index, mode, true)
	}
	if err == nil {
		err = s.restore(resume, resumeAt)
	}
	if err != nil {
		s.fail(buf, err)
		return lexer.Token{}, false
	}
	return tok, true
}

func (s *lexerTokenSource[S]) relexAt(buf *[]lexer.Token, index int, mode string) (relexUndo, bool) {
	s.fill(buf, index)
	if _, ok := s.snapshotBefore(*buf, index); !ok {
		return relexUndo{}, false
	}
	saved := s.cutOverridesFrom(index)
	s.overrides = append(s.overrides, override{index, mode})
	s.truncate(buf, index)
	s.fill(buf, index)
	return relexUndo{index: index, saved: saved}, true
}

func (s *lexerTokenSource[S]) undo(buf *[]lexer.Token, u relexUndo) {
	s.cutOverridesFrom(u.index)
	s.work += int64(len(u.saved))
	s.overrides = append(s.overrides, u.saved...)
	s.truncate(buf, u.index)
}

func (s *lexerTokenSource[S]) relexableCount() int { return s.relexableSeen }
func (s *lexerTokenSource[S]) tokensSeen() int     { return s.highWater }
func (s *lexerTokenSource[S]) charsSeen() int      { return s.charHigh }
func (s *lexerTokenSource[S]) workCount() int64    { return s.work }
func (s *lexerTokenSource[S]) failure() error      { return s.failed }

// tokenHasType reports whether t is a token of kind name (tokType is name's
// built-in TokenType), with exactly matchToken's rule and none of its side
// effects: the type name first, then the built-in type, where a bare NAME
// matches only by type name. A LEX_ERROR is never of any kind.
func tokenHasType(t *lexer.Token, name string, tokType lexer.TokenType) bool {
	if isLexError(t) {
		return false
	}
	tn := t.TypeName
	if tn == "" {
		tn = tokenTypeName(*t)
	}
	return tn == name || (t.Type == tokType && tokType != lexer.TokenName)
}

// isEOF reports whether t is an end of input, by matchToken's rule (the type
// name, or the built-in type when there is none), and not a LEX_ERROR.
func isEOF(t *lexer.Token) bool {
	return !isLexError(t) && tokenTypeName(*t) == "EOF"
}
