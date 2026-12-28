package graph

import (
	"fmt"
	"math"
	"math/rand"
	"reflect"
	"testing"
)

// Independent existence oracle: degrees and support reachability come only
// from raw edge bits, without Graph or the production traversal.
func eulerOracle(e [][]bool) bool {
	n := len(e)
	degree := make([]int, n)
	first := -1
	count := 0
	for i := 0; i < n; i++ {
		for j := i; j < n; j++ {
			if e[i][j] {
				count++
				if i == j {
					degree[i] += 2
				} else {
					degree[i]++
					degree[j]++
				}
			}
		}
	}
	if count == 0 {
		return true
	}
	odds := 0
	for i, d := range degree {
		if d > 0 && first < 0 {
			first = i
		}
		if d%2 != 0 {
			odds++
		}
	}
	if odds != 0 && odds != 2 {
		return false
	}
	seen := make([]bool, n)
	seen[first] = true
	queue := []int{first}
	for h := 0; h < len(queue); h++ {
		i := queue[h]
		for j := 0; j < n; j++ {
			if i != j && e[i][j] && !seen[j] {
				seen[j] = true
				queue = append(queue, j)
			}
		}
	}
	for i, d := range degree {
		if d > 0 && !seen[i] {
			return false
		}
	}
	return true
}
func eulerTable(n int) [][]bool {
	e := make([][]bool, n)
	for i := range e {
		e[i] = make([]bool, n)
	}
	return e
}
func eulerLabel(i int) string { return fmt.Sprintf("v%02d", i) }
func buildEulerGraph(e [][]bool, repr GraphRepr, reverse bool) *Graph {
	g := New(repr)
	n := len(e)
	for k := 0; k < n; k++ {
		i := k
		if reverse {
			i = n - 1 - k
		}
		g.AddNode(eulerLabel(i))
	}
	weights := []float64{0, -7, math.Inf(1), math.NaN(), 3}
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
				g.AddEdge(eulerLabel(i), eulerLabel(j), weights[(i+j)%len(weights)])
			}
		}
	}
	return g
}

// Route oracle checks every returned step consumes exactly one raw edge.
func validateEulerRoute(t *testing.T, e [][]bool, route []string, ok bool) {
	t.Helper()
	want := eulerOracle(e)
	if ok != want {
		t.Fatalf("existence %t want %t route %v", ok, want, route)
	}
	if !ok {
		if len(route) != 0 {
			t.Fatalf("failed route %v", route)
		}
		return
	}
	n := len(e)
	ids := make(map[string]int, n)
	for i := 0; i < n; i++ {
		ids[eulerLabel(i)] = i
	}
	count := 0
	for i := 0; i < n; i++ {
		for j := i; j < n; j++ {
			if e[i][j] {
				count++
			}
		}
	}
	if count == 0 {
		if len(route) != 0 {
			t.Fatalf("edge-free route %v", route)
		}
		return
	}
	if len(route) != count+1 {
		t.Fatalf("length %d expected %d", len(route), count+1)
	}
	used := eulerTable(n)
	for k := 1; k < len(route); k++ {
		i, oki := ids[route[k-1]]
		j, okj := ids[route[k]]
		if !oki || !okj || !e[i][j] || used[i][j] {
			t.Fatalf("invalid step %d in %v", k, route)
		}
		used[i][j], used[j][i] = true, true
	}
	for i := 0; i < n; i++ {
		for j := i; j < n; j++ {
			if e[i][j] != used[i][j] {
				t.Fatalf("missing edge %d,%d route %v", i, j, route)
			}
		}
	}
}
func TestEulerianTrailControls(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		g := New(repr)
		g.AddNode("isolate")
		if route, ok := EulerianTrail(g); !ok || len(route) != 0 {
			t.Fatalf("%s edge-free %v %t", repr, route, ok)
		}
		g.AddEdge("", "", 5)
		if route, ok := EulerianTrail(g); !ok || !reflect.DeepEqual(route, []string{"", ""}) {
			t.Fatalf("%s empty-label loop %v %t", repr, route, ok)
		}
		g.AddEdge("a", "b", math.NaN())
		g.AddEdge("b", "c", -2)
		if route, ok := EulerianTrail(g); ok || len(route) != 0 {
			t.Fatalf("%s disconnected %v %t", repr, route, ok)
		}
		if err := g.RemoveEdge("", ""); err != nil {
			t.Fatal(err)
		}
		if route, ok := EulerianTrail(g); !ok || !reflect.DeepEqual(route, []string{"a", "b", "c"}) {
			t.Fatalf("%s path %v %t", repr, route, ok)
		}
		g.AddEdge("c", "a", 0)
		if route, ok := EulerianTrail(g); !ok || len(route) != 4 {
			t.Fatalf("%s circuit %v %t", repr, route, ok)
		}
	}
}
func TestEulerianTrailExhaustiveK5Loops(t *testing.T) {
	for code := 0; code < 1<<15; code++ {
		e := eulerTable(5)
		bit := 0
		for i := 0; i < 5; i++ {
			for j := i; j < 5; j++ {
				if code&(1<<bit) != 0 {
					e[i][j], e[j][i] = true, true
				}
				bit++
			}
		}
		for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
			route, ok := EulerianTrail(buildEulerGraph(e, repr, false))
			validateEulerRoute(t, e, route, ok)
		}
	}
}
func TestEulerianTrailSeededHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0xE017))
	for h := 0; h < 512; h++ {
		n := 1 + rng.Intn(8)
		e := eulerTable(n)
		for step := 0; step < 24; step++ {
			i, j := rng.Intn(n), rng.Intn(n)
			e[i][j] = !e[i][j]
			e[j][i] = e[i][j]
			var baseline []string
			var baselineOK bool
			haveBaseline := false
			for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
				for _, reverse := range []bool{false, true} {
					route, ok := EulerianTrail(buildEulerGraph(e, repr, reverse))
					validateEulerRoute(t, e, route, ok)
					if !haveBaseline {
						baseline, baselineOK, haveBaseline = route, ok, true
					} else if ok != baselineOK || !reflect.DeepEqual(route, baseline) {
						t.Fatalf("history=%d step=%d repr=%s reverse=%t route=%v baseline=%v", h, step, repr, reverse, route, baseline)
					}
				}
			}
		}
	}
}
