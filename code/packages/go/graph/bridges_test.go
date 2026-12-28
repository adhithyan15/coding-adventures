package graph

import (
	"reflect"
	"testing"
)

// bridgeModel is intentionally independent of Graph: expected answers come
// from removing one modeled edge and counting components in this table.
type bridgeModel struct {
	n     int
	edges [5][5]bool
}

var bridgeSlots = [][2]int{{0, 1}, {0, 2}, {0, 3}, {0, 4}, {1, 2}, {1, 3}, {1, 4}, {2, 3}, {2, 4}, {3, 4}}

func buildBridgeGraph(model bridgeModel, repr GraphRepr) *Graph {
	g := New(repr)
	for node := 0; node < model.n; node++ {
		g.AddNode(tinyGraphNode(node))
	}
	for left := 0; left < model.n; left++ {
		for right := left + 1; right < model.n; right++ {
			if model.edges[left][right] {
				g.AddEdge(tinyGraphNode(left), tinyGraphNode(right), float64(left*model.n+right+1))
			}
		}
	}
	return g
}

func bridgeComponentCount(model bridgeModel, skipLeft, skipRight int) int {
	seen := [5]bool{}
	components := 0
	for start := 0; start < model.n; start++ {
		if seen[start] {
			continue
		}
		components++
		seen[start] = true
		queue := []int{start}
		for len(queue) > 0 {
			node := queue[0]
			queue = queue[1:]
			for neighbor := 0; neighbor < model.n; neighbor++ {
				if !model.edges[node][neighbor] || (node == skipLeft && neighbor == skipRight) || (node == skipRight && neighbor == skipLeft) || seen[neighbor] {
					continue
				}
				seen[neighbor] = true
				queue = append(queue, neighbor)
			}
		}
	}
	return components
}

func bridgeOracle(model bridgeModel) []WeightedEdge {
	base := bridgeComponentCount(model, -1, -1)
	result := []WeightedEdge{}
	for left := 0; left < model.n; left++ {
		for right := left + 1; right < model.n; right++ {
			if model.edges[left][right] && bridgeComponentCount(model, left, right) > base {
				result = append(result, WeightedEdge{Left: tinyGraphNode(left), Right: tinyGraphNode(right), Weight: float64(left*model.n + right + 1)})
			}
		}
	}
	return result
}

func TestBridgesMeaningfulShapesAndOrdering(t *testing.T) {
	for _, repr := range representations() {
		t.Run(string(repr), func(t *testing.T) {
			g := New(repr)
			for _, node := range []string{"A", "B", "C", "D", "E", "Z"} {
				g.AddNode(node)
			}
			g.AddEdge("A", "B", 7)
			g.AddEdge("B", "C", 8)
			g.AddEdge("C", "A", 9) // A-B-C is a cycle, so none of its edges is a bridge.
			g.AddEdge("C", "D", 10)
			g.AddEdge("D", "E", 11)
			g.AddEdge("Z", "Z", 12) // An isolated self-loop does not connect components.
			want := []WeightedEdge{{Left: "C", Right: "D", Weight: 10}, {Left: "D", Right: "E", Weight: 11}}
			if got := Bridges(g); !reflect.DeepEqual(got, want) {
				t.Fatalf("Bridges() = %#v, want %#v", got, want)
			}
			if got := Bridges(New(repr)); len(got) != 0 {
				t.Fatalf("Bridges(empty) = %#v, want empty", got)
			}
		})
	}
}

func TestBridgesMatchesDeletionOracleForEverySimpleGraphThroughK5(t *testing.T) {
	for graphCode := 0; graphCode < 1<<len(bridgeSlots); graphCode++ {
		model := bridgeModel{n: 5}
		for bit, edge := range bridgeSlots {
			if graphCode&(1<<bit) != 0 {
				model.edges[edge[0]][edge[1]] = true
				model.edges[edge[1]][edge[0]] = true
			}
		}
		want := bridgeOracle(model)
		for _, repr := range representations() {
			got := Bridges(buildBridgeGraph(model, repr))
			if !reflect.DeepEqual(got, want) {
				t.Fatalf("graphCode=%04x repr=%s: Bridges()=%#v, deletion oracle=%#v", graphCode, repr, got, want)
			}
		}
	}
}

func TestBridgeOracleRejectsKnownWrongAnswer(t *testing.T) {
	model := bridgeModel{n: 3}
	model.edges[0][1], model.edges[1][0] = true, true
	model.edges[1][2], model.edges[2][1] = true, true
	wrong := []WeightedEdge{{Left: tinyGraphNode(0), Right: tinyGraphNode(1), Weight: 4}}
	if reflect.DeepEqual(wrong, bridgeOracle(model)) {
		t.Fatal("deletion oracle accepted an answer missing the second path edge")
	}
}

// FuzzBridgesDeletionOracle maps the first byte to a simple graph on zero to
// five nodes and the following ten bits to its possible edges. The bounded
// encoding and f.Add seeds make every failure replayable by its printed input.
func FuzzBridgesDeletionOracle(f *testing.F) {
	f.Add([]byte{0, 0, 0})
	f.Add([]byte{5, 0, 0})
	f.Add([]byte{5, 0xff, 0x03})
	f.Add([]byte{4, 0x21, 0x00})
	f.Fuzz(func(t *testing.T, input []byte) {
		var encoded [3]byte
		copy(encoded[:], input)
		n := int(encoded[0] % 6)
		model := bridgeModel{n: n}
		mask := uint16(encoded[1]) | uint16(encoded[2])<<8
		for bit, edge := range bridgeSlots {
			if edge[1] < n && mask&(1<<bit) != 0 {
				model.edges[edge[0]][edge[1]] = true
				model.edges[edge[1]][edge[0]] = true
			}
		}
		want := bridgeOracle(model)
		for _, repr := range representations() {
			if got := Bridges(buildBridgeGraph(model, repr)); !reflect.DeepEqual(got, want) {
				t.Fatalf("input=%x graph=%#v repr=%s: Bridges()=%#v, oracle=%#v", input, model, repr, got, want)
			}
		}
	})
}
