package warrantsyntax

import (
	"fmt"
	"unicode/utf8"
)

// ─────────────────────────────────────────────────────────────────────────────
// Significant layout (VER04b)
//
// Warrant, like Python, uses indentation for structure:
//
//	warrant m v1          word word word NEWLINE
//	  op f() -> U64       INDENT word word ( ) -> word NEWLINE
//	  claim:              word : NEWLINE
//	    f() == 1          INDENT word ( ) == number NEWLINE
//	                      DEDENT DEDENT          (at end of file)
//
// A parser should not have to count spaces. So this stage turns indentation
// into three invisible tokens:
//
//   - INDENT when a line is indented deeper than the one before;
//   - DEDENT once for each level a line steps back out of; and
//   - NEWLINE at the end of each logical line.
//
// These synthetic tokens occupy no text, so each sits at a zero-width
// position. INDENT and DEDENT sit where the line's first token starts. A
// NEWLINE sits at the start of the line that follows the statement it ends.
// At the end of the file, both sit at the end of the text. A real token has a
// half-open span [Start, End) in the normalized text.
//
// Rules worth knowing:
//
//   - Blank lines and comment-only lines (`-- ...`) do not count: they never
//     change the indentation and produce no tokens.
//   - Inside ( [ { brackets, line breaks and indentation are ignored, so a
//     long parameter list can wrap freely.
//   - A tab in indentation is an error. A tab is one column wide to this
//     reader and some width to every editor, so the structure a person sees
//     could differ from what the parser sees.
//   - Stepping back to a column that no enclosing block started at is an
//     error.
// ─────────────────────────────────────────────────────────────────────────────

const (
	tokenCeiling       = 1_048_576
	defaultTokenBudget = 65_536
	indentDepthCeiling = 256
	defaultIndentDepth = 64
	layoutWorkCeiling  = 3 * 1024 * 1024
)

// LayoutLimits bounds the tokens, the nesting and the work of CaptureLayout.
// Every limit must be at least 1 and at most its ceiling.
//
// The ceilings are generous on purpose, and the token ceiling is costly: a
// million tokens means a few hundred MiB of token values. The default
// profile (65,536 tokens) is small. Go cannot report a failed allocation as
// an error, so callers that raise MaxTokens should size their memory for it.
type LayoutLimits struct {
	MaxTokens      int
	MaxIndentDepth int
	MaxScanWork    int
}

// DefaultLayoutLimits returns the default profile, which is tighter than the
// ceilings for tokens and depth.
func DefaultLayoutLimits() LayoutLimits {
	return LayoutLimits{
		MaxTokens:      defaultTokenBudget,
		MaxIndentDepth: defaultIndentDepth,
		MaxScanWork:    layoutWorkCeiling,
	}
}

// LayoutErrorKind is the closed set of reasons layout capture can refuse.
type LayoutErrorKind uint8

const (
	LayoutInvalidLimits      LayoutErrorKind = iota + 1 // a limit is 0 or above its ceiling
	LayoutWork                                          // the work budget ran out
	LayoutTokenBudget                                   // too many tokens
	LayoutIndentDepth                                   // indentation nested too deep
	LayoutTabInIndentation                              // a tab in a line's indentation
	LayoutInconsistentDedent                            // a dedent to a column no block opened
	// LayoutNoDocument is Go-only: CaptureLayout was handed nil or a
	// document that Admit did not make. The reference reader's types make
	// that impossible, so it never appears in the shared fixtures.
	LayoutNoDocument
)

// String gives the kind's stable name, shared with the reference reader.
func (k LayoutErrorKind) String() string {
	switch k {
	case LayoutInvalidLimits:
		return "InvalidLimits"
	case LayoutWork:
		return "Work"
	case LayoutTokenBudget:
		return "TokenBudget"
	case LayoutIndentDepth:
		return "IndentDepth"
	case LayoutTabInIndentation:
		return "TabInIndentation"
	case LayoutInconsistentDedent:
		return "InconsistentDedent"
	case LayoutNoDocument:
		return "NoDocument"
	}
	return "Unknown"
}

func (k LayoutErrorKind) message() string {
	switch k {
	case LayoutInvalidLimits:
		return "invalid layout limits"
	case LayoutWork:
		return "layout scan work limit exceeded"
	case LayoutTokenBudget:
		return "token budget exceeded"
	case LayoutIndentDepth:
		return "indentation depth limit exceeded"
	case LayoutTabInIndentation:
		return "tabs are forbidden in indentation"
	case LayoutInconsistentDedent:
		return "inconsistent dedent level"
	case LayoutNoDocument:
		return "no admitted document"
	}
	return "unknown layout error"
}

// LayoutError is a refusal, with an original byte range when it has a place.
// Like SourceError, it never carries source text.
type LayoutError struct {
	Kind  LayoutErrorKind
	Range *ByteRange
}

// Code is the stable diagnostic code for every layout failure.
func (e *LayoutError) Code() string { return "W0001" }

func (e *LayoutError) Error() string {
	return fmt.Sprintf("%s: %s", e.Code(), e.Kind.message())
}

// TokenKind says what a token is.
type TokenKind uint8

const (
	TokenIndent  TokenKind = iota + 1 // synthetic: a block opens
	TokenDedent                       // synthetic: a block closes
	TokenNewline                      // synthetic: a logical line ends
	TokenWord                         // a name or keyword: [A-Za-z_][A-Za-z0-9_]*
	TokenSymbol                       // punctuation and operators
	TokenNumber                       // a decimal or hex literal, maybe with a width suffix
	TokenBytes                        // b"..." with its prefix and quotes
	TokenText                         // the inside of "...", without the quotes
)

// String gives the kind's lower-case name, as the shared fixtures spell it.
func (k TokenKind) String() string {
	switch k {
	case TokenIndent:
		return "indent"
	case TokenDedent:
		return "dedent"
	case TokenNewline:
		return "newline"
	case TokenWord:
		return "word"
	case TokenSymbol:
		return "symbol"
	case TokenNumber:
		return "number"
	case TokenBytes:
		return "bytes"
	case TokenText:
		return "text"
	}
	return "unknown"
}

// LayoutToken is one token. Text is a slice of the normalized source (empty
// for synthetic tokens). [Start, End) is its normalized span; a synthetic
// token has Start == End.
type LayoutToken struct {
	Kind      TokenKind
	Text      string
	Start     int
	End       int
	Synthetic bool
}

// OriginalSpan maps the token back to the original bytes. A synthetic token
// maps to a zero-width span.
func (t LayoutToken) OriginalSpan(doc *SourceDocument) (OriginalSpan, bool) {
	return doc.OriginalSpan(t.Start, t.End)
}

// twoByteSymbols are read as one token, never as two.
var twoByteSymbols = [...]string{"->", "=>", "==", "!=", "<=", ">=", "..", "::"}

// numberSuffixes are tried in this order, so `5u16` is never read as `5u1`
// followed by `6`. Each three-byte suffix comes before the two-byte suffix it
// could be mistaken for.
var numberSuffixes = [...]string{"u64", "u32", "u16", "i64", "i32", "i16", "u8", "i8"}

// layoutScanner holds the state of one CaptureLayout call. Nothing outlives
// the call, so two captures never share state.
type layoutScanner struct {
	doc     *SourceDocument
	src     string
	limits  LayoutLimits
	work    int
	tokens  []LayoutToken
	indents []int // columns of the open blocks; the bottom entry is 0
	bracket int   // open ( [ { not yet closed; 0 means layout is significant
}

func (s *layoutScanner) charge(amount int) *LayoutError {
	s.work += amount
	if s.work > s.limits.MaxScanWork {
		return &LayoutError{Kind: LayoutWork}
	}
	return nil
}

func (s *layoutScanner) push(t LayoutToken) *LayoutError {
	if len(s.tokens) >= s.limits.MaxTokens {
		return &LayoutError{Kind: LayoutTokenBudget}
	}
	s.tokens = append(s.tokens, t)
	return nil
}

func (s *layoutScanner) pushSynthetic(kind TokenKind, at int) *LayoutError {
	return s.push(LayoutToken{Kind: kind, Start: at, End: at, Synthetic: true})
}

func (s *layoutScanner) pushReal(kind TokenKind, text string, start, end int) *LayoutError {
	return s.push(LayoutToken{Kind: kind, Text: text, Start: start, End: end})
}

// endStatement adds a NEWLINE at `at` unless the last token already is one,
// or there are no tokens yet. It is how one logical line is closed before the
// next begins.
func (s *layoutScanner) endStatement(at int) *LayoutError {
	if n := len(s.tokens); n == 0 || s.tokens[n-1].Kind == TokenNewline {
		return nil
	}
	return s.pushSynthetic(TokenNewline, at)
}

// CaptureLayout reads an admitted document into tokens.
func CaptureLayout(doc *SourceDocument, limits LayoutLimits) ([]LayoutToken, error) {
	if limits.MaxTokens < 1 || limits.MaxTokens > tokenCeiling ||
		limits.MaxIndentDepth < 1 || limits.MaxIndentDepth > indentDepthCeiling ||
		limits.MaxScanWork < 1 || limits.MaxScanWork > layoutWorkCeiling {
		return nil, &LayoutError{Kind: LayoutInvalidLimits}
	}
	if doc == nil || len(doc.lines) == 0 {
		return nil, &LayoutError{Kind: LayoutNoDocument}
	}
	s := &layoutScanner{doc: doc, src: doc.Normalized(), limits: limits, indents: []int{0}}
	if err := s.run(); err != nil {
		return nil, err
	}
	return s.tokens, nil
}

func (s *layoutScanner) run() *LayoutError {
	src := s.src
	// One charge for the whole text up front, then one per line and one per
	// step of the per-line loop below.
	if err := s.charge(len(src)); err != nil {
		return err
	}
	pos := 0
	for pos < len(src) {
		if err := s.charge(1); err != nil {
			return err
		}
		lineStart := pos
		lineEnd := pos
		for lineEnd < len(src) && src[lineEnd] != '\n' {
			lineEnd++
		}
		if err := s.line(lineStart, lineEnd); err != nil {
			return err
		}
		pos = lineEnd
		if pos < len(src) {
			pos++ // past the '\n'
		}
	}
	// End of file: close the last statement, then every open block.
	if err := s.endStatement(len(src)); err != nil {
		return err
	}
	for len(s.indents) > 1 {
		s.indents = s.indents[:len(s.indents)-1]
		if err := s.pushSynthetic(TokenDedent, len(src)); err != nil {
			return err
		}
	}
	return nil
}

// line handles one physical line, src[start:end), not including its '\n'.
func (s *layoutScanner) line(start, end int) *LayoutError {
	line := s.src[start:end]

	// Measure the indentation. Spaces and tabs each count one column; a tab
	// is refused below, but only where indentation is significant.
	idx, firstTab := 0, -1
	for idx < len(line) && (line[idx] == ' ' || line[idx] == '\t') {
		if line[idx] == '\t' && firstTab < 0 {
			firstTab = start + idx
		}
		idx++
	}
	column := idx

	blank := idx == len(line)
	comment := idx+1 < len(line) && line[idx] == '-' && line[idx+1] == '-'
	if blank || comment {
		return nil
	}

	if s.bracket == 0 {
		if err := s.indentation(start, start+idx, column, firstTab); err != nil {
			return err
		}
	}
	return s.lexLine(start, line, idx)
}

// indentation compares a line's column with the open blocks and emits the
// NEWLINE, INDENT and DEDENT tokens the change implies.
//
//	column > top    open a block:   NEWLINE? INDENT
//	column < top    close blocks:   NEWLINE? DEDENT… down to a matching column
//	column == top   same block:     NEWLINE?
func (s *layoutScanner) indentation(lineStart, firstToken, column, firstTab int) *LayoutError {
	if firstTab >= 0 {
		var r *ByteRange
		if span, ok := s.doc.OriginalSpan(firstTab, firstTab+1); ok {
			r = &ByteRange{Start: span.Start.ByteOffset, End: span.End.ByteOffset}
		}
		return &LayoutError{Kind: LayoutTabInIndentation, Range: r}
	}
	top := s.indents[len(s.indents)-1]
	switch {
	case column > top:
		if len(s.indents) >= s.limits.MaxIndentDepth {
			return &LayoutError{Kind: LayoutIndentDepth}
		}
		if err := s.endStatement(lineStart); err != nil {
			return err
		}
		s.indents = append(s.indents, column)
		return s.pushSynthetic(TokenIndent, firstToken)
	case column < top:
		if err := s.endStatement(lineStart); err != nil {
			return err
		}
		for {
			top := s.indents[len(s.indents)-1]
			if top == column {
				return nil
			}
			if top < column {
				// We stepped past the column without landing on it: no
				// enclosing block started there.
				return &LayoutError{Kind: LayoutInconsistentDedent}
			}
			s.indents = s.indents[:len(s.indents)-1]
			if err := s.pushSynthetic(TokenDedent, firstToken); err != nil {
				return err
			}
		}
	default:
		return s.endStatement(lineStart)
	}
}

// lexLine reads the real tokens of one line, from line[idx:]. Token positions
// are reported in the whole normalized text, so each is offset by start.
func (s *layoutScanner) lexLine(start int, line string, idx int) *LayoutError {
	for idx < len(line) {
		if err := s.charge(1); err != nil {
			return err
		}
		c := line[idx]
		next := byte(0)
		if idx+1 < len(line) {
			next = line[idx+1]
		}
		at := start + idx

		switch {
		case c == ' ' || c == '\t':
			idx++

		case c == '-' && next == '-':
			// A comment runs to the end of the line.
			return nil

		case c == 'b' && next == '"':
			// b"00ff": raw bytes, prefix and quotes included in the text. An
			// unterminated literal runs to the end of the line; the parser
			// rejects it with a better message than this stage could.
			idx += 2
			for idx < len(line) && line[idx] != '"' {
				idx++
			}
			if idx < len(line) {
				idx++
			}
			if err := s.pushReal(TokenBytes, s.src[at:start+idx], at, start+idx); err != nil {
				return err
			}

		case c == '"':
			// "text": the token's text is the inside, the span covers the
			// quotes. A backslash escapes the character after it, which may
			// be multi-byte, so we always step by whole characters.
			idx++
			inner := idx
			for idx < len(line) && line[idx] != '"' {
				if line[idx] == '\\' && idx+1 < len(line) {
					idx++
				}
				_, w := utf8.DecodeRuneInString(line[idx:])
				idx += w
			}
			innerEnd := idx
			if idx < len(line) {
				idx++
			}
			if err := s.pushReal(TokenText, s.src[start+inner:start+innerEnd], at, start+idx); err != nil {
				return err
			}

		case c == '0' && next == 'x':
			// 0x…: every following letter or digit belongs to the literal.
			// The parser checks the digits and suffix and can name the
			// problem; here 0x1D must stay one token, not 0x1 then D.
			idx += 2
			for idx < len(line) && isASCIIAlnum(line[idx]) {
				idx++
			}
			if err := s.pushReal(TokenNumber, s.src[at:start+idx], at, start+idx); err != nil {
				return err
			}

		case c >= '0' && c <= '9':
			for idx < len(line) && line[idx] >= '0' && line[idx] <= '9' {
				idx++
			}
			for _, suffix := range numberSuffixes {
				if len(line)-idx >= len(suffix) && line[idx:idx+len(suffix)] == suffix {
					idx += len(suffix)
					break
				}
			}
			if err := s.pushReal(TokenNumber, s.src[at:start+idx], at, start+idx); err != nil {
				return err
			}

		case isASCIIAlpha(c) || c == '_':
			for idx < len(line) && (isASCIIAlnum(line[idx]) || line[idx] == '_') {
				idx++
			}
			if err := s.pushReal(TokenWord, s.src[at:start+idx], at, start+idx); err != nil {
				return err
			}

		default:
			if idx+1 < len(line) && isTwoByteSymbol(line[idx:idx+2]) {
				idx += 2
			} else {
				// Any other character is a one-character symbol, including
				// non-ASCII ones such as ≤; the parser decides what is legal.
				_, w := utf8.DecodeRuneInString(line[idx:])
				idx += w
			}
			sym := s.src[at : start+idx]
			switch sym {
			case "(", "[", "{":
				s.bracket++
			case ")", "]", "}":
				if s.bracket > 0 {
					s.bracket--
				}
			}
			if err := s.pushReal(TokenSymbol, sym, at, start+idx); err != nil {
				return err
			}
		}
	}
	return nil
}

func isTwoByteSymbol(pair string) bool {
	for _, sym := range twoByteSymbols {
		if pair == sym {
			return true
		}
	}
	return false
}

func isASCIIAlpha(c byte) bool { return c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' }

func isASCIIAlnum(c byte) bool { return isASCIIAlpha(c) || c >= '0' && c <= '9' }
