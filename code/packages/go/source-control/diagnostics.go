package sourcecontrol

import "strconv"

// # Errors and records without fmt
//
// This package does no text formatting at all: it does not import fmt, and
// its errors never carry text built at run time. Two reasons:
//
//  1. Portability. Some hosts, such as a browser running WebAssembly or a
//     very small runtime, may not offer fmt, or may want to collect
//     diagnostics somewhere other than a text stream. Formatting is
//     therefore the composer's choice, made at the application boundary.
//  2. Nothing to depend on (Hyrum's Law). A caller that cannot read a
//     message cannot parse it. Every failure is a value from the closed set
//     Problem, plus at most one number. Callers branch on those.
//
// The pieces:
//
//	Problem   a closed enum of everything that can be refused
//	*Error    a Problem plus the index (a change or a line) it applies to
//	Event     what ChangesOrEverything did, as plain values
//	Recorder  the interface an Event is handed to; the composer injects one
//	          (a log collector, a test double, or Discard)
//
// RenderEvent turns an Event into one line of text using only strconv, for
// composers that want text and have no formatter of their own.

// Problem names one reason this package refused something.
type Problem uint8

const (
	ProblemNone Problem = iota
	ProblemInvalidLimits
	ProblemTooManyChanges
	ProblemUnknownKind
	ProblemEmptyPath
	ProblemPathTooLong
	ProblemPathNotUTF8
	ProblemAbsolutePath
	ProblemControlCharacter
	ProblemBackslash
	ProblemColon
	ProblemEmptySegment
	ProblemDotSegment
	ProblemInvalidRevision
	ProblemIncompleteQuery
	ProblemInputTooLarge
	ProblemMissingFinalNewline
	ProblemIncompleteHeader
	ProblemWrongFormat
	ProblemBadFromLine
	ProblemBadToLine
	ProblemNotAChange
	ProblemOutOfOrder
	ProblemQueryMismatch
	ProblemNotPortable
	problemEnd // one past the last; keep last
)

// String gives the problem's stable code (see tokens.go). Codes are part
// of the log format and are never translated; for a sentence a person
// reads, use a Messages catalog (see messages.go).
func (p Problem) String() string {
	if p < problemEnd {
		return problemCodes[p]
	}
	return unknownCode
}

// Error lets a Problem stand as an error, so callers can write
// errors.Is(err, ProblemOutOfOrder).
func (p Problem) Error() string { return English().Problem(p) }

// Error is a Problem with the position it applies to. Index is the change's
// index, or the line number in a change list, or -1 when there is no
// position. The text never includes paths or revisions: those come from
// outside and are not ours to echo.
type Error struct {
	Problem Problem
	Index   int
}

func (e *Error) Error() string { return e.Problem.Error() }

// Unwrap returns the Problem, so errors.Is matches on it.
func (e *Error) Unwrap() error { return e.Problem }

func fail(p Problem, index int) error { return &Error{Problem: p, Index: index} }

// Event is what ChangesOrEverything did. Problem is set when the fallback
// came from one of this package's own checks; ProviderError is set when the
// provider failed, and is passed through untouched for the composer to
// record however it likes.
type Event struct {
	Outcome       Outcome
	Problem       Problem
	Changes       int // changes in the answer used (0 when everything changed)
	ProviderError error
}

// Recorder receives events. The composer injects one at the application
// boundary: it may write a log line, append to a structured store, count
// fallbacks, or do nothing. Record must not block for long and must not
// panic; it is told, not asked.
type Recorder interface {
	Record(Event)
}

// Discard is a Recorder that keeps nothing.
type Discard struct{}

// Record does nothing.
func (Discard) Record(Event) {}

// RenderEvent writes e as one line of "key=value" pairs, using only strconv.
// The provider's error text is not included: it comes from outside, and a
// composer that wants it can read ProviderError itself.
//
//	outcome=answered changes=3
//	outcome=over-limit problem=too-many-changes
//	outcome=provider-failed provider-error=yes
func RenderEvent(e Event) string {
	s := keyOutcome + e.Outcome.String()
	if e.Problem != ProblemNone {
		s += " " + keyProblem + e.Problem.String()
	}
	if e.Outcome == Answered {
		s += " " + keyChanges + strconv.Itoa(e.Changes)
	}
	if e.ProviderError != nil {
		s += " " + keyProviderError
	}
	return s
}
