package simulated_test

import (
	"sync"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"
	"github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics/simulated"
)

// The double satisfies the interface code is written against.
var _ diagnostics.Recorder[int] = (*simulated.Recorder[int])(nil)

func TestRecorderKeepsEveryEventInOrder(t *testing.T) {
	var r simulated.Recorder[string] // the zero value is ready
	if got := r.Events(); len(got) != 0 {
		t.Fatalf("new recorder has %q", got)
	}
	r.Record("a")
	r.Record("b")
	got := r.Events()
	if len(got) != 2 || got[0] != "a" || got[1] != "b" {
		t.Fatalf("Events = %q", got)
	}
	got[0] = "changed"
	if r.Events()[0] != "a" {
		t.Error("Events shares storage with the recorder")
	}
}

// Run with -race: many goroutines may record at once.
func TestRecorderIsSafeAcrossGoroutines(t *testing.T) {
	var r simulated.Recorder[int]
	var wg sync.WaitGroup
	for i := 0; i < 50; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			r.Record(i)
			_ = r.Events()
		}(i)
	}
	wg.Wait()
	if n := len(r.Events()); n != 50 {
		t.Errorf("kept %d events, want 50", n)
	}
}
