package graph

import (
	"fmt"
	"math"
	"math/rand"
	"testing"
)

// The oracle operates only on raw edge bits. A loop is immediately cyclic;
// otherwise a union that finds equal roots closes a simple undirected cycle.
func rawCycleOracle(edges [][]bool) bool {
	n := len(edges)
	parent := make([]int, n)
	for i := range parent {
		parent[i] = i
	}
	var find func(int) int
	find = func(i int) int {
		for parent[i] != i {
			i = parent[i]
		}
		return i
	}
	for i := 0; i < n; i++ {
		for j := i; j < n; j++ {
			if !edges[i][j] {
				continue
			}
			if i == j {
				return true
			}
			a, b := find(i), find(j)
			if a == b {
				return true
			}
			parent[b] = a
		}
	}
	return false
}
func cycleTable(n int) [][]bool {
	e := make([][]bool, n)
	for i := range e {
		e[i] = make([]bool, n)
	}
	return e
}
func cycleLabel(i int) string {
	if i == 0 {
		return ""
	}
	return fmt.Sprintf("v%02d", i)
}
func buildCycleGraph(e [][]bool, repr GraphRepr, reverse bool) *Graph {
	g := New(repr)
	n := len(e)
	for k := 0; k < n; k++ {
		i := k
		if reverse {
			i = n - 1 - k
		}
		g.AddNode(cycleLabel(i))
	}
	weights := []float64{0, -3, math.NaN(), math.Inf(1), 5}
	for a := 0; a < n; a++ {
		i := a
		if reverse {
			i = n - 1 - a
		}
		for b := 0; b < n; b++ {
			j := b
			if reverse {
				j = n - 1 - b
			}
			if i <= j && e[i][j] {
				g.AddEdge(cycleLabel(i), cycleLabel(j), weights[(i+j)%len(weights)])
			}
		}
	}
	return g
}
func TestHasCycleEmptyLabelControls(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		g := New(repr)
		if HasCycle(g) {
			t.Fatalf("%s empty", repr)
		}
		g.AddNode("")
		if HasCycle(g) {
			t.Fatalf("%s isolated empty label", repr)
		}
		g.AddEdge("", "a", 0)
		if HasCycle(g) {
			t.Fatalf("%s empty-label parent", repr)
		}
		g.AddEdge("a", "b", -3)
		if HasCycle(g) {
			t.Fatalf("%s path", repr)
		}
		g.AddEdge("", "", math.NaN())
		if !HasCycle(g) {
			t.Fatalf("%s empty-label self-loop", repr)
		}
		if err := g.RemoveEdge("", ""); err != nil {
			t.Fatal(err)
		}
		g.AddEdge("b", "", math.Inf(1))
		if !HasCycle(g) {
			t.Fatalf("%s triangle", repr)
		}
	}
}
func TestHasCycleRawDSUExhaustiveK5Loops(t *testing.T) {
	for mask := 0; mask < 1<<15; mask++ {
		e := cycleTable(5)
		bit := 0
		for i := 0; i < 5; i++ {
			for j := i; j < 5; j++ {
				if mask&(1<<bit) != 0 {
					e[i][j], e[j][i] = true, true
				}
				bit++
			}
		}
		want := rawCycleOracle(e)
		for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
			for _, reverse := range []bool{false, true} {
				if got := HasCycle(buildCycleGraph(e, repr, reverse)); got != want {
					t.Fatalf("mask=%04x repr=%s reverse=%t got=%t want=%t", mask, repr, reverse, got, want)
				}
			}
		}
	}
}
func TestHasCycleRawDSUSeededHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0xC1C1E))
	for h := 0; h < 512; h++ {
		n := 1 + rng.Intn(8)
		e := cycleTable(n)
		for step := 0; step < 24; step++ {
			i, j := rng.Intn(n), rng.Intn(n)
			e[i][j] = !e[i][j]
			e[j][i] = e[i][j]
			want := rawCycleOracle(e)
			for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
				for _, reverse := range []bool{false, true} {
					if got := HasCycle(buildCycleGraph(e, repr, reverse)); got != want {
						t.Fatalf("history=%d step=%d repr=%s reverse=%t got=%t want=%t", h, step, repr, reverse, got, want)
					}
				}
			}
		}
	}
}
func TestRawCycleOracleRecognizesSelfLoop(t *testing.T) {
	e := cycleTable(1)
	e[0][0] = true
	if !rawCycleOracle(e) {
		t.Fatal("oracle missed self-loop")
	}
}
