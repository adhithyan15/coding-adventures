package diagnostics

import (
	"errors"
	"strconv"
)

// # Recorders: where diagnostics go
//
// A library does not decide where its diagnostics go. It hands each one, as
// a value, to a Recorder that it was given as a parameter. The composer (the
// program's main, or a test) picks the Recorder at the application
// boundary:
//
//	a log collector   writes RenderEvent(e) lines somewhere
//	a store           keeps the structured values
//	a counter         counts problems by code
//	a test double     simulated.Recorder, which keeps every event
//	Discard           keeps nothing
//
// There is no global or default Recorder (CLAUDE.md 16 and 17): code that
// was not given one has nowhere to send diagnostics, which is visible in its
// signature.

// Recorder receives events of type E. A package picks E: its own event type,
// or the ready-made Event[P] below.
//
// Record must not block for long and must not panic; it is told, not asked.
type Recorder[E any] interface {
	Record(E)
}

// Discard is a Recorder that keeps nothing.
type Discard[E any] struct{}

// Record does nothing.
func (Discard[E]) Record(E) {}

// Event is the ready-made event for "this problem happened": the same facts
// as an Error, as plain values.
type Event[P Problem] struct {
	Problem P
	Index   int
	Fields  []Field
	Err     error
}

// EventOf finds the first *Error[P] in err's chain and returns it as an
// Event. It reports false when there is none (err is nil, or comes from
// another package). A composer can record any error it receives this way:
//
//	if e, ok := diagnostics.EventOf[policyfix.Problem](err); ok {
//		rec.Record(e)
//	}
//
// The event gets its own copy of the error's fields, so a Recorder that
// keeps or edits them cannot change the error.
func EventOf[P Problem](err error) (Event[P], bool) {
	var e *Error[P]
	// A typed-nil *Error in the chain matches errors.As and leaves e nil:
	// it carries no problem, so it is not an event (and must not panic).
	if !errors.As(err, &e) || e == nil {
		return Event[P]{}, false
	}
	return Event[P]{Problem: e.Problem, Index: e.Index, Fields: copyFields(e.Fields), Err: e.Err}, true
}

// RenderEvent writes e as one line of key=value pairs, using only strconv,
// for composers that want text and have no formatter of their own:
//
//	problem=read-failed
//	problem=bad-line index=3
//	problem=read-failed path="/tmp/a b" cause=yes
//
// The rules that keep a line one record:
//
//   - index appears only when it is not NoIndex.
//   - Each field's value is quoted with strconv.Quote, so a value holding a
//     newline, a quote or the text problem=x cannot start a second record
//     or a second field. A key that is not a token is written as
//     invalid-key, for the same reason.
//   - A key that repeats one of RenderEvent's own names (problem, index,
//     cause, invalid-key) is also written as invalid-key. Otherwise
//     Field{Key: "problem", Value: "none"} would put a second problem= on
//     the line, and a reader that keeps the last value of a key would read
//     the wrong problem.
//   - The cause's text is never written, only cause=yes. It comes from
//     outside; a composer that wants it can read Err itself.
func RenderEvent[P Problem](e Event[P]) string {
	s := keyProblem + e.Problem.String()
	if e.Index != NoIndex {
		s += " " + keyIndex + strconv.Itoa(e.Index)
	}
	for _, f := range e.Fields {
		key := f.Key
		if !IsToken(key) || reservedKey(key) {
			key = invalidKey
		}
		s += " " + key + "=" + strconv.Quote(f.Value)
	}
	if e.Err != nil {
		s += " " + keyCause
	}
	return s
}

// reservedKey reports whether key is one of the names RenderEvent writes
// itself, which a Field may not reuse.
func reservedKey(key string) bool {
	switch key {
	case nameProblem, nameIndex, nameCause, invalidKey:
		return true
	}
	return false
}
