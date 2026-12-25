package sourcecontrol

import (
	"context"
	"unicode"
	"unicode/utf8"
)

// Revision is an opaque name for a point in history. This package checks
// only that it is a bounded, printable, single-line token; what it means is
// up to the adapter that receives it. A git adapter reads "origin/main", a
// Mercurial adapter reads a changeset hash, a cloud-storage adapter might
// read a snapshot id. The caller hands revisions over without reading them.
type Revision struct{ text string }

// maxRevisionBytes bounds a revision token.
const maxRevisionBytes = 256

// NewRevision wraps a revision token. It refuses (ProblemInvalidRevision) a
// token that is empty, longer than 256 bytes, not UTF-8, or contains
// whitespace or control characters, so that a revision always fits on one
// line of a change list and in one argument.
func NewRevision(text string) (Revision, error) {
	if text == "" || len(text) > maxRevisionBytes || !utf8.ValidString(text) {
		return Revision{}, fail(ProblemInvalidRevision, -1)
	}
	for _, r := range text {
		// Spaces, controls and invisible format characters (such as
		// bidirectional overrides) could make one token look like another.
		if unicode.IsSpace(r) || unicode.IsControl(r) || unicode.Is(unicode.Cf, r) {
			return Revision{}, fail(ProblemInvalidRevision, -1)
		}
	}
	return Revision{text: text}, nil
}

// Text returns the token. Only adapters should read it.
func (r Revision) Text() string { return r.text }

// IsZero reports whether the revision was never set.
func (r Revision) IsZero() bool { return r.text == "" }

// Query asks what changed on To since the point it shares with From.
//
// For a store with ancestry that point is the common ancestor; for a store
// without ancestry, or for two revisions whose histories share no point at
// all, it is From itself (KILN19 §3). Either way the caller asks the same
// question and reads the same kind of answer.
type Query struct {
	From Revision
	To   Revision
}

// Valid reports whether both revisions were set.
func (q Query) Valid() bool { return !q.From.IsZero() && !q.To.IsZero() }

// ChangeProvider answers "what changed?". Callers depend on this interface,
// never on an adapter. An adapter returns a canonical ChangeSet (from
// NewChangeSet or EverythingChanged) or an error.
type ChangeProvider interface {
	Changes(ctx context.Context, q Query) (ChangeSet, error)
}

// Outcome says how ChangesOrEverything reached its answer. Branch on this,
// not on error text.
type Outcome uint8

const (
	Answered       Outcome = iota // the provider's answer was used
	NoProvider                    // there was no provider: everything changed
	InvalidQuery                  // the query lacked a revision: everything changed
	ProviderFailed                // the provider returned an error: everything changed
	TooLate                       // the context ended before the answer was used: everything changed
	OverLimit                     // the answer or the limits were out of bounds: everything changed
	outcomeEnd                    // one past the last; keep last
)

// String gives the outcome's stable code (see tokens.go).
func (o Outcome) String() string {
	if o < outcomeEnd {
		return outcomeCodes[o]
	}
	return unknownCode
}

// ChangesOrEverything asks p, and returns its answer only if everything went
// right; otherwise it returns EverythingChanged. Either way it hands one
// Event to rec, and returns the Outcome so the caller can branch on it.
//
// rec is where diagnostics go: the composer chooses it (a log collector, a
// test double, Discard). A nil rec records nothing.
//
// This is the only way a change set should reach code that skips work.
func ChangesOrEverything(ctx context.Context, p ChangeProvider, q Query, limits Limits, rec Recorder) (ChangeSet, Outcome) {
	set, ev := changesOrEverything(ctx, p, q, limits)
	if ev.Outcome != Answered {
		set = EverythingChanged()
	}
	if rec != nil {
		rec.Record(ev)
	}
	return set, ev.Outcome
}

func changesOrEverything(ctx context.Context, p ChangeProvider, q Query, limits Limits) (ChangeSet, Event) {
	switch {
	case p == nil:
		return ChangeSet{}, Event{Outcome: NoProvider}
	case !q.Valid():
		return ChangeSet{}, Event{Outcome: InvalidQuery, Problem: ProblemIncompleteQuery}
	case !limits.Valid():
		return ChangeSet{}, Event{Outcome: OverLimit, Problem: ProblemInvalidLimits}
	}
	set, err := p.Changes(ctx, q)
	if err != nil {
		return ChangeSet{}, Event{Outcome: ProviderFailed, ProviderError: err}
	}
	if ctx.Err() != nil {
		// The answer arrived after the caller gave up: do not trust it.
		return ChangeSet{}, Event{Outcome: TooLate}
	}
	// An adapter built its set with its own limits; re-check against the
	// caller's, which may be tighter. NewChangeSet already guaranteed valid
	// paths and canonical order, whatever the adapter.
	if set.Len() > limits.MaxChanges {
		return ChangeSet{}, Event{Outcome: OverLimit, Problem: ProblemTooManyChanges}
	}
	for _, ch := range set.changes {
		if len(ch.Path) > limits.MaxPathBytes {
			return ChangeSet{}, Event{Outcome: OverLimit, Problem: ProblemPathTooLong}
		}
	}
	return set, Event{Outcome: Answered, Changes: set.Len()}
}
