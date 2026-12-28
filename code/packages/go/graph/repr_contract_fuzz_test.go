package graph

import (
	"errors"
	"testing"
)

// FuzzGraphReprConstructors replays bounded arbitrary byte strings as reprs.
func FuzzGraphReprConstructors(f *testing.F) {
	for _, value := range []string{"", string(AdjacencyList), string(AdjacencyMatrix), "matrix", "\x00", "矩阵"} {
		f.Add([]byte(value))
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 32 {
			return
		}
		repr := GraphRepr(string(data))
		valid := repr == "" || repr == AdjacencyList || repr == AdjacencyMatrix
		checked, err := NewChecked(repr)
		checkedConcurrent, concurrentErr := NewConcurrentGraphChecked(repr)
		if !valid {
			if checked != nil || !errors.Is(err, ErrInvalidGraphRepr) {
				t.Fatalf("invalid repr %q was accepted: graph=%v err=%v", repr, checked, err)
			}
			if checkedConcurrent != nil || !errors.Is(concurrentErr, ErrInvalidGraphRepr) {
				t.Fatalf("invalid concurrent repr %q was accepted: graph=%v err=%v", repr, checkedConcurrent, concurrentErr)
			}
		} else if err != nil || checked == nil {
			t.Fatalf("valid repr %q rejected: graph=%v err=%v", repr, checked, err)
		} else if concurrentErr != nil || checkedConcurrent == nil {
			t.Fatalf("valid concurrent repr %q rejected: graph=%v err=%v", repr, checkedConcurrent, concurrentErr)
		}
		legacy := New(repr)
		wantRepr := repr
		if repr == "" {
			wantRepr = AdjacencyList
		}
		if legacy.Repr() != wantRepr {
			t.Fatalf("legacy Repr(%q) = %q, want %q", repr, legacy.Repr(), wantRepr)
		}
		legacy.AddEdge("z", "a", 2)
		if !legacy.HasEdge("a", "z") {
			t.Fatal("legacy edge missing")
		}
		if valid && checked.Repr() != wantRepr {
			t.Fatal("checked repr mismatch")
		}
		legacyConcurrent := NewConcurrentGraph(repr)
		if legacyConcurrent.Repr() != wantRepr {
			t.Fatal("legacy concurrent repr mismatch")
		}
		if valid && checkedConcurrent.Repr() != wantRepr {
			t.Fatal("checked concurrent repr mismatch")
		}
	})
}
