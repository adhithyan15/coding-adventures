package neuralframework_test

import (
	"encoding/json"
	"errors"
	"math"
	"math/rand"
	"os"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func checkAttentionGrid(t *testing.T, got, want nn.Grid, tolerance float64) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("row count %d, want %d", len(got), len(want))
	}
	for i, row := range got {
		if len(row) != len(want[i]) {
			t.Fatalf("row %d length %d, want %d", i, len(row), len(want[i]))
		}
		for j, value := range row {
			if math.IsNaN(value) || math.IsInf(value, 0) || math.Abs(value-want[i][j]) > tolerance {
				t.Fatalf("[%d,%d] got %.17g, want %.17g", i, j, value, want[i][j])
			}
		}
	}
}

func TestScaledDotProductLogitsNN12Fixture(t *testing.T) {
	raw, err := os.ReadFile("../../../specs/fixtures/attention-qkv-v1/labs/00-three-token-qkv.json")
	if err != nil {
		t.Fatal(err)
	}
	var fixture struct {
		Expected struct {
			Queries, Keys nn.Grid
			Scores        nn.Grid `json:"scaled_score_matrix"`
		}
	}
	if err := json.Unmarshal(raw, &fixture); err != nil {
		t.Fatal(err)
	}
	got, err := nn.ScaledDotProductLogits(fixture.Expected.Queries, fixture.Expected.Keys)
	if err != nil {
		t.Fatal(err)
	}
	checkAttentionGrid(t, got, fixture.Expected.Scores, 1e-15)
}

func TestScaledDotProductLogitsRectangularOneHot(t *testing.T) {
	query := nn.Grid{{1, 0, 0}, {0, 0, 2}}
	key := nn.Grid{{3, 4, 5}, {-2, 1, 0}, {0, 7, -1}, {6, 0.5, 4}}
	denominator := math.Sqrt(3)
	got, err := nn.ScaledDotProductLogits(query, key)
	if err != nil {
		t.Fatal(err)
	}
	checkAttentionGrid(t, got, nn.Grid{
		{3 / denominator, -2 / denominator, 0, 6 / denominator},
		{10 / denominator, 0, -2 / denominator, 8 / denominator},
	}, 0)
	upstream := nn.Grid{{0, 0, 0, 0}, {0, 0, 7, 0}}
	gradient, err := nn.ScaledDotProductLogitsBackward(query, key, upstream)
	if err != nil {
		t.Fatal(err)
	}
	g := 7 / denominator
	checkAttentionGrid(t, gradient.Query, nn.Grid{{0, 0, 0}, {0, 7 * g, -g}}, 0)
	checkAttentionGrid(t, gradient.Key, nn.Grid{{0, 0, 0}, {0, 0, 0}, {0, 0, 2 * g}, {0, 0, 0}}, 0)
	if math.Float64bits(got[0][0]) != math.Float64bits(3/denominator) {
		t.Fatal("logits did not use the binary64 denominator directly")
	}
}

func TestScaledDotProductLogitsSharedInputAndOwnership(t *testing.T) {
	input := nn.Grid{{1, 2}, {3, 4}}
	upstream := nn.Grid{{2, 0}, {0, 0}}
	output, err := nn.ScaledDotProductLogits(input, input)
	if err != nil {
		t.Fatal(err)
	}
	gradient, err := nn.ScaledDotProductLogitsBackward(input, input, upstream)
	if err != nil {
		t.Fatal(err)
	}
	g := 2 / math.Sqrt(2)
	checkAttentionGrid(t, gradient.Query, nn.Grid{{g, 2 * g}, {0, 0}}, 0)
	checkAttentionGrid(t, gradient.Key, nn.Grid{{g, 2 * g}, {0, 0}}, 0)
	output[0][0], gradient.Query[0][0] = 99, 100
	if input[0][0] != 1 || upstream[0][0] != 2 || gradient.Key[0][0] != g {
		t.Fatal("an owned result aliases an input or the other gradient")
	}
	input[0][1], upstream[0][0] = -80, -90
	if gradient.Query[0][1] != 2*g || gradient.Key[0][1] != 2*g {
		t.Fatal("input reuse changed the saved gradients")
	}
}

func TestScaledDotProductLogitsValidationAndRetry(t *testing.T) {
	largest := math.MaxFloat64
	for _, tc := range []struct {
		query, key nn.Grid
	}{
		{nil, nn.Grid{{1}}},
		{nn.Grid{{1}}, nil},
		{nn.Grid{{}}, nn.Grid{{}}},
		{nn.Grid{{1}, {2, 3}}, nn.Grid{{4}}},
		{nn.Grid{{1}}, nn.Grid{{1}, {}}},
		{nn.Grid{{1}}, nn.Grid{{2, 3}}},
		{nn.Grid{{math.NaN()}}, nn.Grid{{1}}},
		{nn.Grid{{0}}, nn.Grid{{math.Inf(-1)}}},
		{nn.Grid{{1}, {largest}}, nn.Grid{{2}}},
		{nn.Grid{{largest, largest}}, nn.Grid{{1, 1}}},
	} {
		got, err := nn.ScaledDotProductLogits(tc.query, tc.key)
		if got != nil || !errors.Is(err, nn.ErrScaledDotProductLogits) {
			t.Fatalf("invalid forward returned data or wrong error: %v %v", got, err)
		}
	}
	for _, tc := range []struct {
		query, key, upstream nn.Grid
	}{
		{nil, nn.Grid{{1}}, nil},
		{nn.Grid{{1}}, nn.Grid{{1}}, nil},
		{nn.Grid{{1}}, nn.Grid{{1}}, nn.Grid{{1, 2}}},
		{nn.Grid{{1}, {1}}, nn.Grid{{1}}, nn.Grid{{1}, {}}},
		{nn.Grid{{1}}, nn.Grid{{1}}, nn.Grid{{math.Inf(1)}}},
		{nn.Grid{{1}, {largest}}, nn.Grid{{1}}, nn.Grid{{0}, {2}}},
		{nn.Grid{{1}}, nn.Grid{{0}, {largest}}, nn.Grid{{0, 2}}},
		{nn.Grid{{0}}, nn.Grid{{1}, {1}}, nn.Grid{{largest, largest}}},
		{nn.Grid{{1}, {1}}, nn.Grid{{0}}, nn.Grid{{largest}, {largest}}},
	} {
		got, err := nn.ScaledDotProductLogitsBackward(tc.query, tc.key, tc.upstream)
		if got.Query != nil || got.Key != nil || !errors.Is(err, nn.ErrScaledDotProductLogits) {
			t.Fatalf("invalid backward returned partial data or wrong error: %v %v", got, err)
		}
	}
	query := nn.Grid{{2}, {largest}}
	key := nn.Grid{{1}}
	if _, err := nn.ScaledDotProductLogitsBackward(query, key, nn.Grid{{1}, {2}}); !errors.Is(err, nn.ErrScaledDotProductLogits) {
		t.Fatalf("expected late backward refusal: %v", err)
	}
	got, err := nn.ScaledDotProductLogitsBackward(query, key, nn.Grid{{1}, {0}})
	if err != nil {
		t.Fatal(err)
	}
	checkAttentionGrid(t, got.Query, nn.Grid{{1}, {0}}, 0)
	checkAttentionGrid(t, got.Key, nn.Grid{{2}}, 0)
}

func attentionGrid(rows, columns int) nn.Grid {
	result := make(nn.Grid, rows)
	for i := range result {
		result[i] = make([]float64, columns)
	}
	return result
}

func TestScaledDotProductLogitsWorkAndF64Rounding(t *testing.T) {
	queries, keys := attentionGrid(256, 16), attentionGrid(256, 16)
	if got, err := nn.ScaledDotProductLogits(queries, keys); err != nil || len(got) != 256 || len(got[0]) != 256 {
		t.Fatalf("exact tap-work boundary was refused: %v", err)
	}
	if got, err := nn.ScaledDotProductLogitsBackward(queries, keys, attentionGrid(256, 256)); err != nil || len(got.Query) != 256 || len(got.Key) != 256 {
		t.Fatalf("backward tap-work boundary was refused: %v", err)
	}
	for _, dims := range [][3]int{{257, 1, 1}, {1, 257, 1}, {1, 1, 257}, {256, 256, 17}} {
		q, k := attentionGrid(dims[0], dims[2]), attentionGrid(dims[1], dims[2])
		if output, err := nn.ScaledDotProductLogits(q, k); output != nil || !errors.Is(err, nn.ErrScaledDotProductLogits) {
			t.Fatalf("accepted over-budget dimensions %v", dims)
		}
		if gradient, err := nn.ScaledDotProductLogitsBackward(q, k, attentionGrid(dims[0], dims[1])); gradient.Query != nil || gradient.Key != nil || !errors.Is(err, nn.ErrScaledDotProductLogits) {
			t.Fatalf("accepted over-budget backward dimensions %v", dims)
		}
	}
	// Each product rounds before addition. Fusing the final operation leaves
	// a negative residual where the specified computation yields +0.
	tiny := math.Ldexp(1, -27)
	out, err := nn.ScaledDotProductLogits(nn.Grid{{1, 1 + tiny}}, nn.Grid{{-1, 1 - tiny}})
	if err != nil || len(out) != 1 || len(out[0]) != 1 || math.Float64bits(out[0][0]) != 0 {
		t.Fatalf("separate product rounding failed: %v %v", out, err)
	}
}

// Use feature-first accumulation and a reciprocal in the reference. The
// bounded inputs keep the reference accurate independently of operation order.
func attentionReference(query, key nn.Grid) nn.Grid {
	scores := attentionGrid(len(query), len(key))
	for feature := range query[0] {
		for j, row := range key {
			for i := range query {
				scores[i][j] += query[i][feature] * row[feature]
			}
		}
	}
	scale := 1 / math.Sqrt(float64(len(query[0])))
	for i := range scores {
		for j := range scores[i] {
			scores[i][j] *= scale
		}
	}
	return scores
}

func TestScaledDotProductLogitsIndependentFiniteDifferences(t *testing.T) {
	random := rand.New(rand.NewSource(1206))
	values := func(rows, depth int) nn.Grid {
		grid := attentionGrid(rows, depth)
		for _, row := range grid {
			for j := range row {
				row[j] = 4*random.Float64() - 2
			}
		}
		return grid
	}
	checked, largestDrift := 0, 0.0
	for trial := 0; trial < 128; trial++ {
		qRows, kRows, depth := 1+random.Intn(6), 1+random.Intn(7), 1+random.Intn(6)
		query, key, upstream := values(qRows, depth), values(kRows, depth), values(qRows, kRows)
		scores, err := nn.ScaledDotProductLogits(query, key)
		if err != nil {
			t.Fatal(err)
		}
		checkAttentionGrid(t, scores, attentionReference(query, key), 3e-15)
		gradient, err := nn.ScaledDotProductLogitsBackward(query, key, upstream)
		if err != nil {
			t.Fatal(err)
		}
		loss := func() float64 {
			result := 0.0
			for i, row := range attentionReference(query, key) {
				for j, value := range row {
					result += value * upstream[i][j]
				}
			}
			return result
		}
		compare := func(input, output nn.Grid) {
			const h = 1e-6
			for i, row := range input {
				for j, original := range row {
					row[j] = original + h
					plus := loss()
					row[j] = original - h
					minus := loss()
					row[j] = original
					drift := math.Abs(output[i][j] - (plus-minus)/(2*h))
					if math.IsNaN(drift) || drift > 1e-7 {
						t.Fatalf("trial %d coordinate [%d,%d] derivative drift %.9g", trial, i, j, drift)
					}
					checked++
					largestDrift = math.Max(largestDrift, drift)
				}
			}
		}
		compare(query, gradient.Query)
		compare(key, gradient.Key)
		for _, row := range upstream {
			for j := range row {
				row[j] *= -0.5
			}
		}
		second, err := nn.ScaledDotProductLogitsBackward(query, key, upstream)
		if err != nil {
			t.Fatal(err)
		}
		for _, first := range []nn.Grid{gradient.Query, gradient.Key} {
			for _, row := range first {
				for j := range row {
					row[j] *= -0.5
				}
			}
		}
		checkAttentionGrid(t, second.Query, gradient.Query, 1e-15)
		checkAttentionGrid(t, second.Key, gradient.Key, 1e-15)
	}
	t.Logf("128 seeded shapes, %d finite differences, maximum absolute error %.9g", checked, largestDrift)
}
