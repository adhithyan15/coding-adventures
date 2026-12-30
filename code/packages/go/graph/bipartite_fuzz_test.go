package graph

import "testing"

// Byte 0 bounds the vertex count to eight. The remaining bytes select edges
// in row-major upper-triangle order, including loops. Missing bytes mean no
// edge; the first byte after the edge slots selects insertion order, and
// later bytes are ignored. Every failure can be replayed as a hex input.
func FuzzIsBipartiteAssignmentModel(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {3, 0, 1, 1, 1, 0, 1, 1}, {5, 1, 0, 0, 0, 0, 0}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		n := 0
		if len(data) > 0 {
			n = int(data[0]) % 9
		}
		edges := newBipartiteTable(n)
		slot := 1
		for left := 0; left < n; left++ {
			for right := left; right < n; right++ {
				if slot < len(data) && data[slot]&1 != 0 {
					edges[left][right], edges[right][left] = true, true
				}
				slot++
			}
		}
		reverse := len(data) > slot && data[slot]&1 != 0
		for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
			if got := IsBipartite(buildBipartiteGraph(edges, repr, reverse)); !bipartiteAccepts(edges, got) {
				t.Fatalf("data=%x repr=%s reverse=%t got=%t want=%t", data, repr, reverse, got, bipartiteAssignmentOracle(edges))
			}
		}
	})
}
