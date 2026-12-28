package graph

import (
	"errors"
	"reflect"
	"strings"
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
		})
	}
}

func TestNewCheckedInvalidReprErrorDoesNotEchoInput(t *testing.T) {
	repr := GraphRepr(strings.Repeat("\x00\n", 32768))
	checked, err := NewChecked(repr)
	if checked != nil || err != ErrInvalidGraphRepr {
		t.Fatalf("long invalid repr: graph=%v, error=%v; want nil and the fixed sentinel", checked, err)
	}
}
