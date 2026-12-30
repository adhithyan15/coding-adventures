package graph

import (
	"fmt"
	"math"
	"math/rand"
	"testing"
)

// This oracle owns a Boolean edge table. It never asks Graph for neighbors or
// borrows the implementation's traversal: it tries every two-color assignment.
func bipartiteAssignmentOracle(edges [][]bool) bool {
	n := len(edges)
	for assignment := 0; assignment < 1<<n; assignment++ {
		valid := true
		for left := 0; left < n && valid; left++ {
			for right := left; right < n; right++ {
				if edges[left][right] && ((assignment>>left)&1 == (assignment>>right)&1) {
					valid = false
					break
				}
			}
		}
		if valid {
			return true
		}
	}
	return false
}

// All model comparisons, including fabricated-result controls, use this one
// acceptance rule. A stale result must be checked against the mutated table.
func bipartiteAccepts(edges [][]bool, result bool) bool {
	return result == bipartiteAssignmentOracle(edges)
}

func newBipartiteTable(n int) [][]bool {
	edges := make([][]bool, n)
	for i := range edges {
		edges[i] = make([]bool, n)
	}
	return edges
}

func buildBipartiteGraph(edges [][]bool, repr GraphRepr, reverse bool) *Graph {
	g := New(repr)
	n := len(edges)
	for k := 0; k < n; k++ {
		i := k
		if reverse {
			i = n - 1 - k
		}
		g.AddNode(fmt.Sprintf("node-%02d", i))
	}
	for k := 0; k < n; k++ {
		left := k
		if reverse {
			left = n - 1 - k
		}
		for j := 0; j < n; j++ {
			right := j
			if reverse {
				right = n - 1 - j
			}
			if right >= left && edges[left][right] {
				// Weight is deliberately irrelevant; zero takes the package's
				// default-to-one path, and infinity remains a stored topological edge.
				weights := []float64{0, -3, math.Inf(1), 7}
				g.AddEdge(fmt.Sprintf("node-%02d", left), fmt.Sprintf("node-%02d", right), weights[(left+right)%len(weights)])
			}
		}
	}
	return g
}

func TestIsBipartiteControls(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		t.Run(string(repr), func(t *testing.T) {
			g := New(repr)
			if !IsBipartite(g) {
				t.Fatal("empty graph")
			}
			for _, node := range []string{"isolated", "a", "b", "c", "d", "e"} {
				g.AddNode(node)
			}
			if !IsBipartite(g) {
				t.Fatal("isolates")
			}
			g.AddEdge("a", "b", 0)
			g.AddEdge("b", "c", -3)
			g.AddEdge("d", "e", math.Inf(1))
			if !IsBipartite(g) {
				t.Fatal("disconnected weighted paths")
			}
			g.AddEdge("a", "c", 4)
			if IsBipartite(g) {
				t.Fatal("odd cycle")
			}
			if err := g.RemoveEdge("a", "c"); err != nil {
				t.Fatal(err)
			}
			g.AddEdge("isolated", "isolated", 1)
			if IsBipartite(g) {
				t.Fatal("self loop")
			}
		})
	}
}

func TestIsBipartiteExhaustiveFiveNodeTopologies(t *testing.T) {
	// Fifteen unordered pairs including five diagonal slots: 2^15 states.
	const n = 5
	for code := 0; code < 1<<15; code++ {
		edges := newBipartiteTable(n)
		bit := 0
		for left := 0; left < n; left++ {
			for right := left; right < n; right++ {
				if code&(1<<bit) != 0 {
					edges[left][right] = true
					edges[right][left] = true
				}
				bit++
			}
		}
		for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
			if got := IsBipartite(buildBipartiteGraph(edges, repr, false)); !bipartiteAccepts(edges, got) {
				t.Fatalf("code=%04x repr=%s got=%t want=%t", code, repr, got, bipartiteAssignmentOracle(edges))
			}
		}
	}
}

func TestIsBipartiteSeededMutationHistories(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		rng := rand.New(rand.NewSource(0xB1A7))
		for history := 0; history < 512; history++ {
			n := 6 + rng.Intn(7)
			edges := newBipartiteTable(n)
			for step := 0; step < 40; step++ {
				left, right := rng.Intn(n), rng.Intn(n)
				edges[left][right] = !edges[left][right]
				edges[right][left] = edges[left][right]
				for _, reverse := range []bool{false, true} {
					if got := IsBipartite(buildBipartiteGraph(edges, repr, reverse)); !bipartiteAccepts(edges, got) {
						t.Fatalf("repr=%s history=%d step=%d reverse=%t got=%t want=%t", repr, history, step, reverse, got, bipartiteAssignmentOracle(edges))
					}
				}
			}
		}
	}
}

func TestIsBipartiteFabricatedResultsFailModelPredicate(t *testing.T) {
	edges := newBipartiteTable(3)
	edges[0][1], edges[1][0] = true, true
	edges[1][2], edges[2][1] = true, true
	prior := bipartiteAssignmentOracle(edges)
	if !prior || !bipartiteAccepts(edges, prior) || bipartiteAccepts(edges, false) {
		t.Fatal("path result or fabricated extra rejection was accepted")
	}
	edges[2][0], edges[0][2] = true, true
	if bipartiteAccepts(edges, true) || bipartiteAccepts(edges, prior) {
		t.Fatal("fabricated skipped or stale result was accepted after adding the closing edge")
	}
}
