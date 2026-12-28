package graph

import (
	"reflect"
	"sort"
	"testing"
)

// edgeModel is deliberately represented as a plain slice and uses its own
// endpoint normalization, independent of the graph's edge-key helpers.
type edgeModel struct {
	left   string
	right  string
	weight float64
}

func modelEdges(edges []edgeModel) []WeightedEdge {
	out := make([]WeightedEdge, 0, len(edges))
	for _, edge := range edges {
		left, right := edge.left, edge.right
		if right < left {
			left, right = right, left
		}
		out = append(out, WeightedEdge{Left: left, Right: right, Weight: edge.weight})
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Weight != out[j].Weight {
			return out[i].Weight < out[j].Weight
		}
		if out[i].Left != out[j].Left {
			return out[i].Left < out[j].Left
		}
		return out[i].Right < out[j].Right
	})
	return out
}

func assertEdgesMatchModel(t *testing.T, repr GraphRepr, nodes []string, edges []edgeModel, reverse bool) {
	t.Helper()
	g := New(repr)
	if reverse {
		for i := len(nodes) - 1; i >= 0; i-- {
			g.AddNode(nodes[i])
		}
	} else {
		for _, node := range nodes {
			g.AddNode(node)
		}
	}
	if reverse {
		for i := len(edges) - 1; i >= 0; i-- {
			e := edges[i]
			g.AddEdge(e.left, e.right, e.weight)
		}
	} else {
		for _, e := range edges {
			g.AddEdge(e.left, e.right, e.weight)
		}
	}

	got := g.Edges()
	want := modelEdges(edges)
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("repr=%s reverse=%t Edges() = %#v, want %#v", repr, reverse, got, want)
	}
}

func TestEdgesCanonicalParityAndOrdering(t *testing.T) {
	nodes := []string{"zeta", "alpha", "mu", "beta"}
	edges := []edgeModel{
		{left: "zeta", right: "alpha", weight: 4},
		{left: "mu", right: "alpha", weight: 4},
		{left: "beta", right: "zeta", weight: -2},
		{left: "mu", right: "beta", weight: 1},
		{left: "zeta", right: "zeta", weight: -2},
	}
	want := []WeightedEdge{
		{Left: "beta", Right: "zeta", Weight: -2},
		{Left: "zeta", Right: "zeta", Weight: -2},
		{Left: "beta", Right: "mu", Weight: 1},
		{Left: "alpha", Right: "mu", Weight: 4},
		{Left: "alpha", Right: "zeta", Weight: 4},
	}
	for _, repr := range representations() {
		for _, reverse := range []bool{false, true} {
			g := New(repr)
			if reverse {
				for i := len(nodes) - 1; i >= 0; i-- {
					g.AddNode(nodes[i])
				}
				for i := len(edges) - 1; i >= 0; i-- {
					e := edges[i]
					g.AddEdge(e.left, e.right, e.weight)
				}
			} else {
				for _, node := range nodes {
					g.AddNode(node)
				}
				for _, e := range edges {
					g.AddEdge(e.left, e.right, e.weight)
				}
			}
			before := g.Nodes()
			got := g.Edges()
			if !reflect.DeepEqual(got, want) {
				t.Errorf("repr=%s reverse=%t Edges() = %#v, want %#v", repr, reverse, got, want)
			}
			if after := g.Nodes(); !reflect.DeepEqual(after, before) {
				t.Errorf("Edges() mutated nodes: before %#v, after %#v", before, after)
			}
			if again := g.Edges(); !reflect.DeepEqual(again, want) {
				t.Errorf("second Edges() = %#v after first call, want %#v", again, want)
			}
			for _, edge := range edges {
				weight, err := g.EdgeWeight(edge.left, edge.right)
				if err != nil || weight != edge.weight {
					t.Errorf("EdgeWeight(%q, %q) after Edges() = %v, %v; want %v", edge.left, edge.right, weight, err, edge.weight)
				}
			}
		}
	}
}

func TestEdgesExhaustFourNodeSimpleGraphSubsets(t *testing.T) {
	nodes := []string{"delta", "alpha", "charlie", "bravo"}
	weights := []float64{-3, 2, 2}
	pairs := make([][2]string, 0, 6)
	for i := range nodes {
		for j := i + 1; j < len(nodes); j++ {
			pairs = append(pairs, [2]string{nodes[i], nodes[j]})
		}
	}
	for subset := 0; subset < 1<<len(pairs); subset++ {
		for state, weight := range weights {
			edges := make([]edgeModel, 0, len(pairs))
			for pairIndex, pair := range pairs {
				if subset&(1<<pairIndex) != 0 {
					edges = append(edges, edgeModel{left: pair[0], right: pair[1], weight: weight + float64(pairIndex%2)*float64(state)})
				}
			}
			for _, repr := range representations() {
				assertEdgesMatchModel(t, repr, nodes, edges, false)
				assertEdgesMatchModel(t, repr, nodes, edges, true)
			}
		}
	}
}

// FuzzEdgesCanonicalParity caps each input at five nodes and ten possible
// simple edges. Edge weights are chosen from negative and positive nonzero
// values because Graph.AddEdge treats zero as the default weight 1.
func FuzzEdgesCanonicalParity(f *testing.F) {
	f.Add([]byte{5, 1, 2, 0, 2, 1, 0, 2, 1, 2, 0})
	f.Add([]byte{4, 0xff, 0x31, 0x82, 0x17, 0x4a, 0x93})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			input = input[:64]
		}
		nodeCount := 2
		if len(input) > 0 {
			nodeCount += int(input[0] % 4)
		}
		nodes := make([]string, nodeCount)
		for i := range nodes {
			nodes[i] = string(rune('a' + nodeCount - i - 1)) // reverse lexical insertion order
		}
		values := []float64{-7, -1, 2, 5}
		edges := make([]edgeModel, 0, nodeCount*(nodeCount-1)/2)
		at := 1
		for i := range nodes {
			for j := i + 1; j < len(nodes); j++ {
				if at < len(input) && input[at]&1 != 0 {
					valueIndex := 0
					if at+1 < len(input) {
						valueIndex = int(input[at+1]) % len(values)
					}
					edges = append(edges, edgeModel{left: nodes[i], right: nodes[j], weight: values[valueIndex]})
				}
				at += 2
			}
		}
		for _, repr := range representations() {
			assertEdgesMatchModel(t, repr, nodes, edges, false)
			assertEdgesMatchModel(t, repr, nodes, edges, true)
		}
	})
}
