package graph

import (
	"fmt"
	"math"
	"math/bits"
	"math/rand"
	"strings"
	"testing"
)

// This oracle uses only raw edge states; it enumerates all candidate subsets
// rather than using Graph.Edges, its sorter, or the production disjoint set.
type mstRawEdge struct{ i, j, w int }

func mstRawTable(n int) [][]int {
	v := make([][]int, n)
	for i := range v {
		v[i] = make([]int, n)
	}
	return v
}
func mstWeight(s int) int   { return []int{0, -2, 1, 4}[s] }
func mstLabel(i int) string { return fmt.Sprintf("v%02d", i) }
func mstRawEdges(v [][]int) []mstRawEdge {
	e := []mstRawEdge{}
	for i := range v {
		for j := i; j < len(v); j++ {
			if v[i][j] != 0 {
				e = append(e, mstRawEdge{i, j, mstWeight(v[i][j])})
			}
		}
	}
	return e
}
func mstRawOracle(v [][]int) (int, bool) {
	n := len(v)
	if n <= 1 {
		return 0, true
	}
	e := mstRawEdges(v)
	best, found := 0, false
	for mask := 0; mask < 1<<len(e); mask++ {
		if bits.OnesCount(uint(mask)) != n-1 {
			continue
		}
		adjacency := make([][]bool, n)
		for i := range adjacency {
			adjacency[i] = make([]bool, n)
		}
		sum := 0
		valid := true
		for k, edge := range e {
			if mask&(1<<k) != 0 {
				if edge.i == edge.j {
					valid = false
					break
				}
				adjacency[edge.i][edge.j], adjacency[edge.j][edge.i] = true, true
				sum += edge.w
			}
		}
		if !valid {
			continue
		}
		seen := make([]bool, n)
		seen[0] = true
		queue := []int{0}
		for h := 0; h < len(queue); h++ {
			i := queue[h]
			for j := 0; j < n; j++ {
				if adjacency[i][j] && !seen[j] {
					seen[j] = true
					queue = append(queue, j)
				}
			}
		}
		for _, yes := range seen {
			if !yes {
				valid = false
				break
			}
		}
		if valid && (!found || sum < best) {
			best, found = sum, true
		}
	}
	return best, found
}
func mstBuild(v [][]int, repr GraphRepr, reverse bool) *Graph {
	g := New(repr)
	n := len(v)
	for k := 0; k < n; k++ {
		i := k
		if reverse {
			i = n - 1 - k
		}
		g.AddNode(mstLabel(i))
	}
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
			if i <= j && v[i][j] != 0 {
				g.AddEdge(mstLabel(i), mstLabel(j), float64(mstWeight(v[i][j])))
			}
		}
	}
	return g
}
func checkMSTRaw(t *testing.T, v [][]int, repr GraphRepr, reverse bool) {
	t.Helper()
	got, err := MinimumSpanningTree(mstBuild(v, repr, reverse))
	want, exists := mstRawOracle(v)
	if !exists {
		if err == nil || len(got) != 0 {
			t.Fatalf("disconnected repr=%s reverse=%t got=%v err=%v", repr, reverse, got, err)
		}
		return
	}
	expected := len(v) - 1
	if expected < 0 {
		expected = 0
	}
	if err != nil || len(got) != expected {
		t.Fatalf("repr=%s reverse=%t got=%v err=%v", repr, reverse, got, err)
	}
	ids := map[string]int{}
	for i := range v {
		ids[mstLabel(i)] = i
	}
	used := map[[2]int]bool{}
	sum := 0
	for _, e := range got {
		i, ok1 := ids[e.Left]
		j, ok2 := ids[e.Right]
		if !ok1 || !ok2 {
			t.Fatal("unknown endpoint")
		}
		if i > j {
			i, j = j, i
		}
		key := [2]int{i, j}
		if i == j || used[key] || v[i][j] == 0 || e.Weight != float64(mstWeight(v[i][j])) {
			t.Fatalf("invalid selected edge %#v", e)
		}
		used[key] = true
		sum += mstWeight(v[i][j])
	}
	if sum != want {
		t.Fatalf("repr=%s reverse=%t sum=%d brute=%d", repr, reverse, sum, want)
	}
}
func TestMinimumSpanningTreeNonfinitePrecedence(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		for _, weight := range []float64{math.NaN(), math.Inf(1), math.Inf(-1)} {
			for _, shape := range []string{"singleton-loop", "connected-unselected-loop", "disconnected-edge"} {
				g := New(repr)
				switch shape {
				case "singleton-loop":
					g.AddEdge("a", "a", weight)
				case "connected-unselected-loop":
					g.AddEdge("a", "b", -2)
					g.AddEdge("a", "a", weight)
				case "disconnected-edge":
					g.AddNode("isolated")
					g.AddEdge("a", "b", weight)
				}
				got, err := MinimumSpanningTree(g)
				if err == nil || !strings.Contains(err.Error(), "finite edge weights") || len(got) != 0 {
					t.Fatalf("repr=%s weight=%v shape=%s got=%v err=%v", repr, weight, shape, got, err)
				}
			}
		}
	}
}
func TestMinimumSpanningTreeFiniteSubsetOracleK3(t *testing.T) {
	// Six slots including loops, each absent/-2/1/4: 4^6=4096 states.
	for code := 0; code < 1<<12; code++ {
		v := mstRawTable(3)
		state := code
		for i := 0; i < 3; i++ {
			for j := i; j < 3; j++ {
				v[i][j], v[j][i] = state&3, state&3
				state >>= 2
			}
		}
		for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
			for _, reverse := range []bool{false, true} {
				checkMSTRaw(t, v, repr, reverse)
			}
		}
	}
}
func TestMinimumSpanningTreeSeededFiniteHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0x5A7E))
	for h := 0; h < 512; h++ {
		n := 2 + rng.Intn(3)
		v := mstRawTable(n)
		for step := 0; step < 12; step++ {
			i, j := rng.Intn(n), rng.Intn(n)
			v[i][j] = rng.Intn(4)
			v[j][i] = v[i][j]
			for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
				for _, reverse := range []bool{false, true} {
					checkMSTRaw(t, v, repr, reverse)
				}
			}
		}
	}
}
