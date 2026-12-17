// Package simulated provides a scripted ChangeProvider and a collecting
// Recorder, for tests of code that consumes the source-control port.
//
// Only tests import this package, so it is never linked into a shipped
// binary. There is no flag or setting that switches a program to it.
package simulated

import (
	"context"
	"sync"

	sourcecontrol "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
)

// Provider returns a fixed answer or a fixed error, and records the queries
// it was asked.
//
//   - Hang makes it block until the context ends, like a stuck store.
//   - Cancel, when set, is called just before answering, to model an answer
//     that arrives after the caller's deadline.
type Provider struct {
	Answer sourcecontrol.ChangeSet
	Err    error
	Hang   bool
	Cancel context.CancelFunc

	mu      sync.Mutex
	queries []sourcecontrol.Query
}

// Changes returns the scripted answer.
func (p *Provider) Changes(ctx context.Context, q sourcecontrol.Query) (sourcecontrol.ChangeSet, error) {
	p.mu.Lock()
	p.queries = append(p.queries, q)
	p.mu.Unlock()
	if p.Hang {
		<-ctx.Done()
		return sourcecontrol.ChangeSet{}, ctx.Err()
	}
	if p.Cancel != nil {
		p.Cancel()
	}
	return p.Answer, p.Err
}

// Queries returns a copy of every query received, in order.
func (p *Provider) Queries() []sourcecontrol.Query {
	p.mu.Lock()
	defer p.mu.Unlock()
	return append([]sourcecontrol.Query(nil), p.queries...)
}

// Recorder keeps every event it is given.
type Recorder struct {
	mu     sync.Mutex
	events []sourcecontrol.Event
}

// Record keeps e.
func (r *Recorder) Record(e sourcecontrol.Event) {
	r.mu.Lock()
	r.events = append(r.events, e)
	r.mu.Unlock()
}

// Events returns a copy of every event recorded, in order.
func (r *Recorder) Events() []sourcecontrol.Event {
	r.mu.Lock()
	defer r.mu.Unlock()
	return append([]sourcecontrol.Event(nil), r.events...)
}
