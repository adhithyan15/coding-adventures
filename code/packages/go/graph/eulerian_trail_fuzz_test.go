package graph

import "testing"

// Byte zero selects 0–8 vertices. The upper-triangle bytes encode each edge,
// including loops. The first post-edge byte selects insertion order; later
// bytes are ignored. Missing edge bytes mean absent edges.
func FuzzEulerianTrailRawEdgeModel(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 1}, {3, 0, 1, 0, 1, 0, 1}, {5, 1, 0, 1, 0, 1, 0}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		n := 0
		if len(data) > 0 {
			n = int(data[0]) % 9
		}
		e := eulerTable(n)
		slot := 1
		for i := 0; i < n; i++ {
			for j := i; j < n; j++ {
				if slot < len(data) && data[slot]&1 != 0 {
					e[i][j], e[j][i] = true, true
				}
				slot++
			}
		}
		reverse := slot < len(data) && data[slot]&1 != 0
		for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
			route, ok := EulerianTrail(buildEulerGraph(e, repr, reverse))
			validateEulerRoute(t, e, route, ok)
		}
	})
}
