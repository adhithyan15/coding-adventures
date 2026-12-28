package graph

import "testing"

// Byte zero bounds n to 0–4. Upper-triangle bytes choose absent/-2/1/4;
// first post-edge byte controls insertion order. Extra bytes are ignored.
func FuzzMinimumSpanningTreeFiniteSubsetOracle(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 1}, {3, 0, 1, 2, 0, 3, 0}, {4, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		n := 0
		if len(data) > 0 {
			n = int(data[0]) % 5
		}
		v := mstRawTable(n)
		slot := 1
		for i := 0; i < n; i++ {
			for j := i; j < n; j++ {
				if slot < len(data) {
					v[i][j] = int(data[slot]) % 4
					v[j][i] = v[i][j]
				}
				slot++
			}
		}
		reverse := slot < len(data) && data[slot]&1 != 0
		for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
			checkMSTRaw(t, v, repr, reverse)
		}
	})
}
