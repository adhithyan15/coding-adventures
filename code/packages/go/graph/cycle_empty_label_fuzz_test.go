package graph

import "testing"

// Byte zero bounds vertex count to 0–8; subsequent upper-triangle bytes
// encode edges including loops. The first post-edge byte reverses insertion
// order. Missing bytes mean absent edges; trailing bytes are ignored.
func FuzzHasCycleRawDSU(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 1}, {2, 0, 1, 0}, {3, 0, 1, 0, 1, 0, 1}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		n := 0
		if len(data) > 0 {
			n = int(data[0]) % 9
		}
		e := cycleTable(n)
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
		want := rawCycleOracle(e)
		for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
			if got := HasCycle(buildCycleGraph(e, repr, reverse)); got != want {
				t.Fatalf("data=%x repr=%s got=%t want=%t", data, repr, got, want)
			}
		}
	})
}
