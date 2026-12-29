package graph

import (
	"fmt"
	"reflect"
	"sort"
	"testing"
)

func componentCountAfterRemoving(g *Graph, removed string) int {
	seen := make(map[string]bool)
	components := 0
	for _, start := range g.Nodes() {
		if start == removed || seen[start] {
			continue
		}
		components++
		queue := []string{start}
		seen[start] = true
		for len(queue) > 0 {
			node := queue[0]
			queue = queue[1:]
			neighbors, _ := g.Neighbors(node)
			for _, neighbor := range neighbors {
				if neighbor != removed && !seen[neighbor] {
					seen[neighbor] = true
					queue = append(queue, neighbor)
				}
			}
		}
	}
	return components
}

func articulationDeletionOracle(g *Graph) []string {
	baseline := componentCountAfterRemoving(g, "\x00not-a-vertex")
	result := make([]string, 0)
	for _, node := range g.Nodes() {
		if componentCountAfterRemoving(g, node) > baseline {
			result = append(result, node)
		}
	}
	sort.Strings(result)
	return result
}

func graphFromMask(repr GraphRepr, n int, mask uint16) *Graph {
	g := New(repr)
	// Reverse insertion order makes matrix storage order differ from lexical
	// output order and ensures representation order cannot leak into results.
	for i := n - 1; i >= 0; i-- {
		g.AddNode(fmt.Sprintf("v%d", i))
	}
	bit := uint(0)
	for i := 0; i < n; i++ {
		for j := i + 1; j < n; j++ {
			if mask&(1<<bit) != 0 {
				g.AddEdge(fmt.Sprintf("v%d", i), fmt.Sprintf("v%d", j), 1)
			}
			bit++
		}
	}
	return g
}

func TestArticulationPointsExhaustiveK5DeletionOracle(t *testing.T) {
	for _, repr := range representations() {
		for mask := uint16(0); mask < 1<<10; mask++ {
			g := graphFromMask(repr, 5, mask)
			want := articulationDeletionOracle(g)
			got := ArticulationPoints(g)
			if !reflect.DeepEqual(got, want) {
				t.Fatalf("repr=%s mask=%010b: got %v, deletion oracle %v", repr, mask, got, want)
			}
			if !sort.StringsAreSorted(got) {
				t.Fatalf("repr=%s mask=%010b: output not sorted: %v", repr, mask, got)
			}
		}
	}

	// Negative control: an always-empty implementation disagrees with the
	// independent oracle on the labeled five-vertex path mask.
	control := graphFromMask(AdjacencyList, 5, (1<<0)|(1<<4)|(1<<7)|(1<<9))
	if want := articulationDeletionOracle(control); len(want) == 0 {
		t.Fatal("negative control failed: oracle did not detect path cut vertices")
	}
}

func TestArticulationPointsEdgeCasesAndDeepChain(t *testing.T) {
	for _, repr := range representations() {
		g := New(repr)
		g.AddNode("isolate")
		g.AddEdge("loop", "loop", 1)
		g.AddEdge("a", "b", 1)
		g.AddEdge("b", "c", 1)
		if got, want := ArticulationPoints(g), []string{"b"}; !reflect.DeepEqual(got, want) {
			t.Fatalf("repr=%s edge cases: got %v, want %v", repr, got, want)
		}

		chain := New(repr)
		size := 10_000
		if repr == AdjacencyMatrix {
			// Matrix storage is quadratic; retain a deep recursion check without
			// allocating the 800 MB matrix that 10,000 vertices would require.
			size = 1_000
		}
		for i := 0; i < size; i++ {
			chain.AddNode(fmt.Sprintf("n%05d", i))
			if i > 0 {
				chain.AddEdge(fmt.Sprintf("n%05d", i-1), fmt.Sprintf("n%05d", i), 1)
			}
		}
		got := ArticulationPoints(chain)
		last := fmt.Sprintf("n%05d", size-2)
		if len(got) != size-2 || got[0] != "n00001" || got[len(got)-1] != last {
			t.Fatalf("repr=%s deep chain: count=%d first/last=%q/%q", repr, len(got), got[0], got[len(got)-1])
		}
	}
}

func TestArticulationPointsDeterministicByteReplay(t *testing.T) {
	// Fixed LCG state and fixed byte decoding make this corpus replayable.
	state := uint32(0x6d2b79f5)
	for sample := 0; sample < 512; sample++ {
		bytes := make([]byte, 12)
		for i := range bytes {
			state = state*1664525 + 1013904223
			bytes[i] = byte(state >> 24)
		}
		n := int(bytes[0] % 6)
		mask := uint16(0)
		for bit := 0; bit < n*(n-1)/2; bit++ {
			if bytes[1+bit/8]&(1<<uint(bit%8)) != 0 {
				mask |= 1 << uint(bit)
			}
		}
		for _, repr := range representations() {
			g := graphFromMask(repr, n, mask)
			if got, want := ArticulationPoints(g), articulationDeletionOracle(g); !reflect.DeepEqual(got, want) {
				t.Fatalf("sample=%d bytes=%x repr=%s mask=%b: got %v, want %v", sample, bytes, repr, mask, got, want)
			}
		}
	}
}

func FuzzArticulationPointBytes(f *testing.F) {
	f.Add([]byte{5, 0b01011001, 0b00000010})
	f.Add([]byte{0})
	f.Add([]byte{4, 0b00100111})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) == 0 {
			return
		}
		n := int(data[0] % 6)
		mask := uint16(0)
		for bit := 0; bit < n*(n-1)/2 && 1+bit/8 < len(data); bit++ {
			if data[1+bit/8]&(1<<uint(bit%8)) != 0 {
				mask |= 1 << uint(bit)
			}
		}
		for _, repr := range representations() {
			g := graphFromMask(repr, n, mask)
			if got, want := ArticulationPoints(g), articulationDeletionOracle(g); !reflect.DeepEqual(got, want) {
				t.Fatalf("data=%x repr=%s: got %v, want %v", data, repr, got, want)
			}
		}
	})
}
