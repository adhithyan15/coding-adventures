package graph

import (
	"errors"
	"fmt"
	"reflect"
	"strings"
	"sync"
	"testing"
)

func TestRepresentationConstructors(t *testing.T) {
	for _, tc := range []struct {
		name       string
		input      GraphRepr
		wantRepr   GraphRepr
		wantMatrix bool
		checkedOK  bool
	}{
		{"empty default", "", AdjacencyList, false, true},
		{"list", AdjacencyList, AdjacencyList, false, true},
		{"matrix", AdjacencyMatrix, AdjacencyMatrix, true, true},
		{"unknown", "adjacency_matrx", "adjacency_matrx", true, false},
		{"unicode unknown", "矩阵", "矩阵", true, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			legacy := New(tc.input)
			if legacy.Repr() != tc.wantRepr {
				t.Fatalf("New(%q).Repr() = %q, want %q", tc.input, legacy.Repr(), tc.wantRepr)
			}
			legacy.AddEdge("z", "a", 2)
			if !legacy.HasEdge("a", "z") || legacy.Size() != 2 {
				t.Fatal("legacy graph failed edge/node operations")
			}
			if tc.wantMatrix {
				if !reflect.DeepEqual(legacy.Nodes(), []string{"z", "a"}) || len(legacy.matrix) != 2 || len(legacy.adj) != 0 {
					t.Fatal("legacy graph did not use matrix storage")
				}
			} else if !reflect.DeepEqual(legacy.Nodes(), []string{"a", "z"}) || len(legacy.adj) != 2 || len(legacy.matrix) != 0 {
				t.Fatal("legacy graph did not use list storage")
			}

			checked, err := NewChecked(tc.input)
			if !tc.checkedOK {
				if checked != nil || !errors.Is(err, ErrInvalidGraphRepr) {
					t.Fatalf("NewChecked(%q) = (%v, %v), want nil and ErrInvalidGraphRepr", tc.input, checked, err)
				}
			} else {
				if err != nil || checked == nil || checked.Repr() != tc.wantRepr {
					t.Fatalf("NewChecked(%q) = (%v, %v), want repr %q", tc.input, checked, err, tc.wantRepr)
				}
				checked.AddEdge("z", "a", 2)
				if !checked.HasEdge("a", "z") || !reflect.DeepEqual(checked.Nodes(), legacy.Nodes()) {
					t.Fatal("checked graph storage diverged from legacy graph")
				}
			}

			concurrent := NewConcurrentGraph(tc.input)
			if concurrent.Repr() != tc.wantRepr {
				t.Fatalf("NewConcurrentGraph(%q).Repr() = %q, want %q", tc.input, concurrent.Repr(), tc.wantRepr)
			}
			if err := concurrent.AddEdge("z", "a", 2); err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(concurrent.Nodes(), legacy.Nodes()) {
				t.Fatal("concurrent graph storage diverged from legacy graph")
			}
			checkedConcurrent, err := NewConcurrentGraphChecked(tc.input)
			if !tc.checkedOK {
				if checkedConcurrent != nil || !errors.Is(err, ErrInvalidGraphRepr) {
					t.Fatalf("NewConcurrentGraphChecked(%q) = (%v, %v), want nil and ErrInvalidGraphRepr", tc.input, checkedConcurrent, err)
				}
			} else {
				if err != nil || checkedConcurrent == nil || checkedConcurrent.Repr() != tc.wantRepr {
					t.Fatalf("NewConcurrentGraphChecked(%q) = (%v, %v), want repr %q", tc.input, checkedConcurrent, err, tc.wantRepr)
				}
				if err := checkedConcurrent.AddEdge("z", "a", 2); err != nil {
					t.Fatal(err)
				}
				if !reflect.DeepEqual(checkedConcurrent.Nodes(), legacy.Nodes()) || checkedConcurrent.state.graph == nil || checkedConcurrent.state.graph.repr != checked.Repr() {
					t.Fatal("checked concurrent graph diverged from checked graph")
				}
			}
		})
	}
}

func TestCheckedConcurrentConstructorParallelOperations(t *testing.T) {
	for _, repr := range []GraphRepr{"", AdjacencyList, AdjacencyMatrix} {
		t.Run(string(repr), func(t *testing.T) {
			g, err := NewConcurrentGraphChecked(repr)
			if err != nil {
				t.Fatal(err)
			}
			var wg sync.WaitGroup
			errCh := make(chan error, 32)
			for i := 0; i < 32; i++ {
				wg.Add(1)
				go func(i int) {
					defer wg.Done()
					errCh <- g.AddEdge("hub", fmt.Sprintf("n%02d", i), 1)
				}(i)
			}
			wg.Wait()
			close(errCh)
			for err := range errCh {
				if err != nil {
					t.Fatal(err)
				}
			}
			snapshot := g.Snapshot()
			if g.Size() != 33 || len(snapshot.Edges()) != 32 || snapshot.Repr() != g.Repr() {
				t.Fatal("parallel writes or snapshot lost graph state")
			}
			for i := 0; i < 32; i++ {
				if !snapshot.HasEdge("hub", fmt.Sprintf("n%02d", i)) {
					t.Fatalf("snapshot missing edge %d", i)
				}
			}
			if err := g.AddEdge("hub", "late", 1); err != nil {
				t.Fatal(err)
			}
			if g.Size() != 34 || len(snapshot.Edges()) != 32 || snapshot.HasNode("late") {
				t.Fatal("snapshot changed after a later write")
			}
		})
	}
}

func TestCheckedConstructorsInvalidReprErrorDoesNotEchoInput(t *testing.T) {
	repr := GraphRepr(strings.Repeat("\x00\n", 32768))
	checked, err := NewChecked(repr)
	if checked != nil || err != ErrInvalidGraphRepr {
		t.Fatalf("long invalid repr: graph=%v, error=%v; want nil and the fixed sentinel", checked, err)
	}
	concurrent, err := NewConcurrentGraphChecked(repr)
	if concurrent != nil || err != ErrInvalidGraphRepr {
		t.Fatalf("long invalid repr: concurrent graph=%v, error=%v; want nil and the fixed sentinel", concurrent, err)
	}
}
