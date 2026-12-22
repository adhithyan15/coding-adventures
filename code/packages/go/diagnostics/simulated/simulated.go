// Package simulated provides a collecting Recorder, for tests of code that
// reports diagnostics through a diagnostics.Recorder (KILN20 §3.3).
//
// Only tests import this package, so it is never linked into a shipped
// binary. There is no flag or setting that switches a program to it.
package simulated

import "sync"

// Recorder keeps every event it is given, in order. It is safe to use from
// several goroutines at once. The zero value is ready to use.
//
//	rec := &simulated.Recorder[diagnostics.Event[mypkg.Problem]]{}
//	mypkg.Do(input, rec)
//	events := rec.Events()
type Recorder[E any] struct {
	mu     sync.Mutex
	events []E
}

// Record keeps e.
func (r *Recorder[E]) Record(e E) {
	r.mu.Lock()
	r.events = append(r.events, e)
	r.mu.Unlock()
}

// Events returns a copy of every event recorded, in order, so a test that
// edits the result cannot change what the Recorder holds.
func (r *Recorder[E]) Events() []E {
	r.mu.Lock()
	defer r.mu.Unlock()
	return append([]E(nil), r.events...)
}
