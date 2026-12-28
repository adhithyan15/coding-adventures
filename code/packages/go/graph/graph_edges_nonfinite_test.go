package graph

import (
	"math"
	"sort"
	"testing"
)

// The oracle compares the two IEEE-754 halves directly. It deliberately does
// not call the production key transform: within the negative half the raw
// pattern order is reversed; within the positive half it is unchanged.
func modelWeightLess(left, right float64) bool {
	a, b := math.Float64bits(left), math.Float64bits(right)
	const sign = uint64(1) << 63
	aNeg, bNeg := a&sign != 0, b&sign != 0
	if aNeg != bNeg {
		return aNeg
	}
	if aNeg {
		return a > b
	}
	return a < b
}

func modelNonfiniteEdges(edges []edgeModel) []WeightedEdge {
	out := make([]WeightedEdge, 0, len(edges))
	for _, edge := range edges {
		left, right := edge.left, edge.right
		if right < left {
			left, right = right, left
		}
		out = append(out, WeightedEdge{Left: left, Right: right, Weight: edge.weight})
	}
	sort.Slice(out, func(i, j int) bool {
		a, b := out[i], out[j]
		if math.Float64bits(a.Weight) != math.Float64bits(b.Weight) {
			return modelWeightLess(a.Weight, b.Weight)
		}
		if a.Left != b.Left {
			return a.Left < b.Left
		}
		return a.Right < b.Right
	})
	return out
}

func assertBitwiseEdges(t *testing.T, got, want []WeightedEdge) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("Edges length = %d, want %d: %#v", len(got), len(want), got)
	}
	for i := range want {
		if got[i].Left != want[i].Left || got[i].Right != want[i].Right ||
			math.Float64bits(got[i].Weight) != math.Float64bits(want[i].Weight) {
			t.Fatalf("edge %d = (%q, %q, %016x), want (%q, %q, %016x)", i,
				got[i].Left, got[i].Right, math.Float64bits(got[i].Weight),
				want[i].Left, want[i].Right, math.Float64bits(want[i].Weight))
		}
	}
}

// AddEdge accepts all of these weights without altering their bits. Both
// representations are checked against a plain-slice model, under every edge
// insertion permutation and two node insertion orders. Reading Edges must
// leave the graph unchanged, even when a weight is NaN.
func assertNonfiniteGraph(t *testing.T, edges []edgeModel, edgeOrder []int, reverseNodes bool) {
	t.Helper()
	want := modelNonfiniteEdges(edges)
	for _, repr := range representations() {
		g := New(repr)
		nodes := []string{"c", "a", "b"}
		if reverseNodes {
			nodes = []string{"b", "a", "c"}
		}
		for _, node := range nodes {
			g.AddNode(node)
		}
		for _, index := range edgeOrder {
			edge := edges[index]
			g.AddEdge(edge.left, edge.right, edge.weight)
		}
		assertBitwiseEdges(t, g.Edges(), want)
		assertBitwiseEdges(t, g.Edges(), want)
		for _, edge := range edges {
			weight, err := g.EdgeWeight(edge.left, edge.right)
			if err != nil || math.Float64bits(weight) != math.Float64bits(edge.weight) {
				t.Fatalf("%s EdgeWeight(%q, %q) = %016x, %v; want %016x", repr,
					edge.left, edge.right, math.Float64bits(weight), err, math.Float64bits(edge.weight))
			}
		}
	}
}

func nonfiniteWeights() []float64 {
	return []float64{
		math.Float64frombits(0xfff8000000000002), // negative quiet NaN, payload 2
		math.Float64frombits(0xfff8000000000001), // negative quiet NaN, payload 1
		math.Float64frombits(0xfff0000000000001), // negative signaling NaN, payload 1
		math.Inf(-1), -7, -1, 1, 7, math.Inf(1),
		math.Float64frombits(0x7ff0000000000001), // positive signaling NaN, payload 1
		math.Float64frombits(0x7ff8000000000001), // positive quiet NaN, payload 1
		math.Float64frombits(0x7ff8000000000002), // positive quiet NaN, payload 2
	}
}

func TestEdgesNonfiniteBitOrder(t *testing.T) {
	values := nonfiniteWeights()
	for i := 1; i < len(values); i++ {
		if !modelWeightLess(values[i-1], values[i]) {
			t.Fatalf("test domain is not increasing at %d", i)
		}
	}
	// Signed zeros have distinct places in the comparator's total order,
	// although the public AddEdge/SetEdgeProperty paths map either to 1.
	negZero := math.Float64frombits(0x8000000000000000)
	if !modelWeightLess(-1, negZero) || !modelWeightLess(negZero, 0) ||
		!modelWeightLess(0, 1) || !(weightOrderKey(negZero) < weightOrderKey(0)) {
		t.Fatal("signed zero ordering differs from the bitwise model")
	}
	for first := range values {
		for second := range values {
			for third := range values {
				edges := []edgeModel{
					{left: "c", right: "a", weight: values[first]},
					{left: "b", right: "a", weight: values[second]},
					{left: "c", right: "b", weight: values[third]},
				}
				for _, order := range [][3]int{{0, 1, 2}, {0, 2, 1}, {1, 0, 2}, {1, 2, 0}, {2, 0, 1}, {2, 1, 0}} {
					for _, reverse := range []bool{false, true} {
						assertNonfiniteGraph(t, edges, order[:], reverse)
					}
				}
			}
		}
	}
}

// The input is replayable by Go's fuzz corpus. Every byte selects one of twelve
// distinct weight patterns; the triangle keeps the oracle independent of
// graph neighbor/enumeration methods. Fuzzing exercises insertion histories
// that the fixed exhaustive loop cannot enumerate over arbitrary byte input.
func FuzzEdgesNonfiniteParity(f *testing.F) {
	f.Add([]byte{0, 8, 9, 2})
	f.Add([]byte{9, 0, 0, 1})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			input = input[:64]
		}
		values := nonfiniteWeights()
		pick := func(i int) float64 {
			if i >= len(input) {
				return values[0]
			}
			return values[int(input[i])%len(values)]
		}
		edges := []edgeModel{
			{left: "c", right: "a", weight: pick(0)},
			{left: "a", right: "b", weight: pick(1)},
			{left: "b", right: "c", weight: pick(2)},
		}
		orders := [][3]int{{0, 1, 2}, {0, 2, 1}, {1, 0, 2}, {1, 2, 0}, {2, 0, 1}, {2, 1, 0}}
		order := orders[0]
		if len(input) > 3 {
			order = orders[int(input[3])%len(orders)]
		}
		assertNonfiniteGraph(t, edges, order[:], len(input) > 4 && input[4]&1 != 0)
	})
}

// Graph's public mutation path maps either signed zero to the default weight
// one. The bitwise comparator distinguishes signed zeros only if such bits
// are present in storage through a future API; this is not an Edges zero case.
func TestEdgesPublicMutationNormalizesSignedZeros(t *testing.T) {
	for _, repr := range representations() {
		g := New(repr)
		g.AddEdge("z", "a", math.Copysign(0, -1))
		g.AddEdge("y", "b", 0)
		for _, edge := range g.Edges() {
			if math.Float64bits(edge.Weight) != math.Float64bits(1) {
				t.Fatalf("repr=%s edge=%#v has non-default zero weight", repr, edge)
			}
		}
	}
}
