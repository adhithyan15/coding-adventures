package graph

import (
	"fmt"
	"testing"
)

// AdjacencyList construction and traversal remain linear in this fixture's
// edge count. A matrix of this size would require quadratic storage.
func TestHasCycleIterativeHundredThousandNodePath(t *testing.T) {
	const nodes = 100_000
	g := New(AdjacencyList)
	first := "n000000"
	previous := first
	g.AddNode(previous)
	for i := 1; i < nodes; i++ {
		current := fmt.Sprintf("n%06d", i)
		g.AddEdge(previous, current, 1)
		previous = current
	}
	g.AddNode("isolate")
	if HasCycle(g) {
		t.Fatal("deep acyclic path reported a cycle")
	}
	g.AddEdge(first, previous, 1)
	if !HasCycle(g) {
		t.Fatal("closing edge did not create a cycle")
	}
	if err := g.RemoveEdge(first, previous); err != nil {
		t.Fatal(err)
	}
	if HasCycle(g) {
		t.Fatal("reopened path reported a cycle")
	}
}

func TestHasCycleIterativeDisconnectedLoopAndEmptyParent(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		g := New(repr)
		g.AddEdge("", "a", 1)
		g.AddEdge("b", "c", 1)
		if HasCycle(g) {
			t.Fatalf("%s disconnected paths reported a cycle", repr)
		}
		g.AddEdge("c", "c", 1)
		if !HasCycle(g) {
			t.Fatalf("%s loop in later component was missed", repr)
		}
	}
}
