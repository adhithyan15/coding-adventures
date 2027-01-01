package graph

import (
	"errors"
	"math"
	"math/rand"
	"reflect"
	"testing"
)

func TestMinimumSpanningForestBasicCasesAndParity(t *testing.T) {
	var want MinimumSpanningForestResult
	for _, repr := range representations() {
		g := New(repr)
		got, err := MinimumSpanningForest(g)
		if err != nil || !reflect.DeepEqual(got, MinimumSpanningForestResult{Edges: []WeightedEdge{}, Components: [][]string{}}) {
			t.Fatalf("empty forest repr=%s: %#v, %v", repr, got, err)
		}
		g.AddEdge("a", "b", -2)
		g.AddEdge("a", "b", 0) // legacy overwrite and zero default remain visible.
		g.AddEdge("b", "c", -4)
		g.AddEdge("a", "a", -100)
		g.AddNode("z")
		got, err = MinimumSpanningForest(g)
		if err != nil {
			t.Fatalf("forest repr=%s: %v", repr, err)
		}
		if repr == representations()[0] {
			want = got
		} else if !reflect.DeepEqual(got, want) {
			t.Fatalf("repr=%s forest differs: %#v vs %#v", repr, got, want)
		}
		if len(got.Edges) != 2 || got.TotalWeight != -3 || !reflect.DeepEqual(got.Components, [][]string{{"a", "b", "c"}, {"z"}}) {
			t.Fatalf("forest repr=%s = %#v", repr, got)
		}
		if _, err := MinimumSpanningTree(g); err == nil {
			t.Fatalf("legacy MST should still reject disconnected graph repr=%s", repr)
		}
	}
}

func TestMinimumSpanningForestRejectsAllNonfiniteStoredWeights(t *testing.T) {
	for _, repr := range representations() {
		for _, weight := range []float64{math.NaN(), math.Inf(1), math.Inf(-1)} {
			g := New(repr)
			g.AddEdge("a", "b", 1)
			if repr == AdjacencyList {
				g.adj["a"]["b"], g.adj["b"]["a"] = weight, weight
			} else {
				i, j := g.nodeIndex["a"], g.nodeIndex["b"]
				g.matrix[i][j], g.matrix[j][i] = weight, weight
			}
			if _, err := MinimumSpanningForest(g); err == nil {
				t.Fatalf("accepted stored weight %v repr=%s", weight, repr)
			}
		}
	}
}

func TestMinimumSpanningForestTiesAreDeterministic(t *testing.T) {
	want := []WeightedEdge{{Left: "a", Right: "b", Weight: 1}, {Left: "a", Right: "c", Weight: 1}}
	for _, repr := range representations() {
		g := New(repr)
		g.AddEdge("c", "b", 1)
		g.AddEdge("c", "a", 1)
		g.AddEdge("b", "a", 1)
		got, err := MinimumSpanningForest(g)
		if err != nil {
			t.Fatalf("repr=%s: %v", repr, err)
		}
		if !reflect.DeepEqual(got.Edges, want) {
			t.Fatalf("repr=%s tie order=%#v, want %#v", repr, got.Edges, want)
		}
	}
}

func TestMinimumSpanningForestCheckedTotalOverflow(t *testing.T) {
	for _, repr := range representations() {
		t.Run(string(repr), func(t *testing.T) {
			t.Run("positive overflow", func(t *testing.T) {
				g := New(repr)
				g.AddEdge("a", "b", math.MaxFloat64)
				g.AddEdge("b", "c", math.MaxFloat64)
				_, err := MinimumSpanningForest(g)
				if !errors.Is(err, ErrForestWeightOverflow) {
					t.Fatalf("overflow error=%v", err)
				}
			})
			t.Run("negative underflow before later cancellation", func(t *testing.T) {
				g := New(repr)
				g.AddEdge("a", "b", -math.MaxFloat64)
				g.AddEdge("b", "c", -math.MaxFloat64)
				g.AddEdge("c", "d", math.MaxFloat64)
				_, err := MinimumSpanningForest(g)
				if !errors.Is(err, ErrForestWeightOverflow) {
					t.Fatalf("underflowing intermediate total error=%v", err)
				}
			})
		})
	}
}

// independentForestOracle enumerates all edge subsets and keeps the cheapest
// acyclic subset that connects every pair connected in the input graph.
func independentForestOracle(nodes []string, edges []WeightedEdge) float64 {
	best := math.Inf(1)
	for mask := 0; mask < 1<<len(edges); mask++ {
		parent := make(map[string]string, len(nodes))
		for _, node := range nodes {
			parent[node] = node
		}
		var find func(string) string
		find = func(n string) string {
			if parent[n] != n {
				parent[n] = find(parent[n])
			}
			return parent[n]
		}
		total, valid := 0.0, true
		for i, e := range edges {
			if mask>>i&1 == 0 {
				continue
			}
			a, b := find(e.Left), find(e.Right)
			if a == b {
				valid = false
				break
			}
			parent[a] = b
			total += e.Weight
		}
		if !valid {
			continue
		}
		// A forest is spanning precisely when its partition matches the graph's.
		spanning := true
		for _, e := range edges {
			if find(e.Left) != find(e.Right) {
				spanning = false
				break
			}
		}
		if spanning && total < best {
			best = total
		}
	}
	return best
}

func TestMinimumSpanningForestExhaustiveFourNodeOracle(t *testing.T) {
	nodes := []string{"a", "b", "c", "d"}
	pairs := [][2]string{{"a", "b"}, {"a", "c"}, {"a", "d"}, {"b", "c"}, {"b", "d"}, {"c", "d"}}
	for code := 0; code < 729; code++ {
		for _, repr := range representations() {
			g := New(repr)
			for _, n := range nodes {
				g.AddNode(n)
			}
			x := code
			for _, pair := range pairs {
				state := x % 3
				x /= 3
				if state != 0 {
					g.AddEdge(pair[0], pair[1], float64(state-2))
				}
			}
			got, err := MinimumSpanningForest(g)
			if err != nil {
				t.Fatalf("code=%d repr=%s: %v", code, repr, err)
			}
			want := independentForestOracle(nodes, g.Edges())
			if got.TotalWeight != want {
				t.Fatalf("code=%d repr=%s total=%v want=%v", code, repr, got.TotalWeight, want)
			}
			if len(got.Edges) != len(nodes)-len(got.Components) {
				t.Fatalf("code=%d repr=%s not a forest: %#v", code, repr, got)
			}
		}
	}
}

func TestMinimumSpanningForestOracleRejectsValidSuboptimalCandidate(t *testing.T) {
	nodes := []string{"a", "b", "c", "d"}
	edges := []WeightedEdge{{"a", "b", 1}, {"b", "c", 1}, {"c", "d", 1}, {"a", "d", 4}}
	optimal := independentForestOracle(nodes, edges)
	if optimal != 3 {
		t.Fatalf("oracle=%v, want 3", optimal)
	}
	// This candidate uses only stored edges and is a connected acyclic tree.
	candidateEdges := []WeightedEdge{edges[0], edges[1], edges[3]}
	if got := independentForestOracle(nodes, candidateEdges); got != 6 {
		t.Fatalf("candidate is not a valid spanning tree, oracle=%v", got)
	}
	if candidate := 6.0; candidate <= optimal {
		t.Fatalf("valid suboptimal negative control unexpectedly passed")
	}
}

func TestMinimumSpanningForestSeededK4Mutations(t *testing.T) {
	const seed = int64(0x4d5346)
	rng := rand.New(rand.NewSource(seed))
	nodes := []string{"a", "b", "c", "d"}
	pairs := [][2]string{{"a", "b"}, {"a", "c"}, {"a", "d"}, {"b", "c"}, {"b", "d"}, {"c", "d"}}
	for caseIndex := 0; caseIndex < 120; caseIndex++ {
		states := make([]int, len(pairs))
		for i := range states {
			states[i] = rng.Intn(4)
		}
		graphs := make([]*Graph, 0, len(representations()))
		for _, repr := range representations() {
			g := New(repr)
			for _, node := range nodes {
				g.AddNode(node)
			}
			for i, pair := range pairs {
				state := states[i]
				if state != 0 {
					g.AddEdge(pair[0], pair[1], float64(state-2))
				}
			}
			graphs = append(graphs, g)
		}
		var want MinimumSpanningForestResult
		for index, g := range graphs {
			got, err := MinimumSpanningForest(g)
			if err != nil {
				t.Fatalf("seed=%d case=%d: %v", seed, caseIndex, err)
			}
			if got.TotalWeight != independentForestOracle(nodes, g.Edges()) {
				t.Fatalf("seed=%d case=%d total=%v", seed, caseIndex, got.TotalWeight)
			}
			if index == 0 {
				want = got
			} else if !reflect.DeepEqual(got, want) {
				t.Fatalf("seed=%d case=%d representation mismatch: %#v != %#v", seed, caseIndex, got, want)
			}
		}
	}
}

func FuzzMinimumSpanningForest(f *testing.F) {
	f.Add([]byte{4, 1, 0, 2, 1, 0, 2})
	f.Add([]byte{1, 0})
	f.Add([]byte{5, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			input = input[:64]
		}
		nodeCount := 1
		if len(input) > 0 {
			nodeCount = int(input[0]%5) + 1
		}
		allNodes := []string{"a", "b", "c", "d", "e"}
		nodes := allNodes[:nodeCount]
		pairs := make([][2]string, 0, 10)
		for left := range nodes {
			for right := left + 1; right < len(nodes); right++ {
				pairs = append(pairs, [2]string{nodes[left], nodes[right]})
			}
		}
		for _, repr := range representations() {
			g := New(repr)
			for _, n := range nodes {
				g.AddNode(n)
			}
			for i, pair := range pairs {
				byteIndex := i + 1
				if len(input) <= byteIndex || input[byteIndex]%3 == 0 {
					continue
				}
				weight := float64(int(input[byteIndex]%5) - 2)
				if weight == 0 {
					weight = 1
				}
				g.AddEdge(pair[0], pair[1], weight)
			}
			got, err := MinimumSpanningForest(g)
			if err != nil {
				t.Fatal(err)
			}
			if got.TotalWeight != independentForestOracle(nodes, g.Edges()) {
				t.Fatalf("repr=%s total=%v", repr, got.TotalWeight)
			}
			if len(got.Edges) != len(nodes)-len(got.Components) {
				t.Fatalf("repr=%s invalid forest %#v", repr, got)
			}
		}
	})
}
