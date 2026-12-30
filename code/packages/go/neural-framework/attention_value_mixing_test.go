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

func checkMixGrid(t *testing.T, got, want nn.Grid, tolerance float64) {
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

func TestMixAttentionValuesNN13Fixture(t *testing.T) {
	raw, err := os.ReadFile("../../../specs/fixtures/attention-softmax-v1/labs/00-three-token-causal-softmax.json")
	if err != nil {
		t.Fatal(err)
	}
	type fixtureRow struct{ Weights, Context []float64 }
	var fixture struct {
		Values   nn.Grid
		Expected struct{ Causal, Unmasked []fixtureRow }
	}
	if err := json.Unmarshal(raw, &fixture); err != nil {
		t.Fatal(err)
	}
	for _, mode := range []struct {
		name string
		rows []fixtureRow
	}{{"causal", fixture.Expected.Causal}, {"unmasked", fixture.Expected.Unmasked}} {
		t.Run(mode.name, func(t *testing.T) {
			weights, context := make(nn.Grid, len(mode.rows)), make(nn.Grid, len(mode.rows))
			for i, row := range mode.rows {
				weights[i], context[i] = row.Weights, row.Context
			}
			got, err := nn.MixAttentionValues(weights, fixture.Values)
			if err != nil {
				t.Fatal(err)
			}
			checkMixGrid(t, got, context, 1e-15)
		})
	}
}

func TestMixAttentionValuesRectangularAndZeroRow(t *testing.T) {
	negativeZero := math.Copysign(0, -1)
	weights := nn.Grid{{2, -1, 0.5}, {0, negativeZero, 0}}
	values := nn.Grid{{1, 4}, {2, -3}, {-4, 2}}
	context, err := nn.MixAttentionValues(weights, values)
	if err != nil {
		t.Fatal(err)
	}
	checkMixGrid(t, context, nn.Grid{{-2, 12}, {0, 0}}, 0)
	for _, cell := range context[1] {
		if math.Float64bits(cell) != 0 {
			t.Fatalf("zero weight row produced bits %#x, want +0", math.Float64bits(cell))
		}
	}
	gradient, err := nn.MixAttentionValuesBackward(weights, values, nn.Grid{{3, -2}, {-5, 4}})
	if err != nil {
		t.Fatal(err)
	}
	checkMixGrid(t, gradient.Weights, nn.Grid{{-5, 12, -16}, {11, -22, 28}}, 0)
	checkMixGrid(t, gradient.Values, nn.Grid{{6, -4}, {-3, 2}, {1.5, -1}}, 0)
	isolated, err := nn.MixAttentionValuesBackward(weights[1:], values, nn.Grid{{-5, 4}})
	if err != nil {
		t.Fatal(err)
	}
	checkMixGrid(t, isolated.Weights, nn.Grid{{11, -22, 28}}, 0)
	for _, row := range isolated.Values {
		for _, cell := range row {
			if math.Float64bits(cell) != 0 {
				t.Fatalf("zero weight row contributed bits %#x to dV", math.Float64bits(cell))
			}
		}
	}
}

func TestMixAttentionValuesAliasedInputs(t *testing.T) {
	input := nn.Grid{{1, 2}, {3, 4}}
	upstream := nn.Grid{{1, 0}, {2, 0}}
	context, err := nn.MixAttentionValues(input, input)
	if err != nil {
		t.Fatal(err)
	}
	gradient, err := nn.MixAttentionValuesBackward(input, input, upstream)
	if err != nil {
		t.Fatal(err)
	}
	checkMixGrid(t, context, nn.Grid{{7, 10}, {15, 22}}, 0)
	checkMixGrid(t, gradient.Weights, nn.Grid{{1, 3}, {2, 6}}, 0)
	checkMixGrid(t, gradient.Values, nn.Grid{{7, 0}, {10, 0}}, 0)
	context[0][0], gradient.Weights[0][0] = 90, 80
	if input[0][0] != 1 || upstream[0][0] != 1 || gradient.Values[0][0] != 7 {
		t.Fatal("returned context or gradients alias borrowed data")
	}
	input[1][1], upstream[1][0] = 100, -30
	if gradient.Weights[1][1] != 6 || gradient.Values[1][0] != 10 {
		t.Fatal("reusing input storage changed returned gradients")
	}
}

func TestMixAttentionValuesValidationAndRetry(t *testing.T) {
	largest := math.MaxFloat64
	for _, tc := range []struct{ weights, values nn.Grid }{
		{nil, nn.Grid{{1}}}, {nn.Grid{{1}}, nil}, {nn.Grid{{}}, nn.Grid{{}}},
		{nn.Grid{{1}}, nn.Grid{{}}}, {nn.Grid{{1, 2}}, nn.Grid{{3}}},
		{nn.Grid{{1}, {2, 3}}, nn.Grid{{4}}}, {nn.Grid{{1, 0}}, nn.Grid{{1}, {3, 4}}},
		{nn.Grid{{math.NaN()}}, nn.Grid{{1}}}, {nn.Grid{{0}}, nn.Grid{{math.Inf(-1)}}},
		{nn.Grid{{0}, {2}}, nn.Grid{{largest}}},
		{nn.Grid{{1, 1}}, nn.Grid{{largest}, {largest}}},
	} {
		got, err := nn.MixAttentionValues(tc.weights, tc.values)
		if got != nil || !errors.Is(err, nn.ErrMixAttentionValues) {
			t.Fatalf("invalid forward returned data or wrong error: %v %v", got, err)
		}
	}
	for _, tc := range []struct{ weights, values, upstream nn.Grid }{
		{nil, nn.Grid{{1}}, nil},
		{nn.Grid{{1}}, nn.Grid{{1}}, nil},
		{nn.Grid{{1}}, nn.Grid{{1}}, nn.Grid{{1, 2}}},
		{nn.Grid{{1}, {2}}, nn.Grid{{3}}, nn.Grid{{1}, {}}},
		{nn.Grid{{0}}, nn.Grid{{1}}, nn.Grid{{math.Inf(1)}}},
		{nn.Grid{{0}}, nn.Grid{{largest}}, nn.Grid{{2}}},
		{nn.Grid{{1}, {largest}}, nn.Grid{{0}}, nn.Grid{{0}, {2}}},
		{nn.Grid{{1}, {1}}, nn.Grid{{0}}, nn.Grid{{largest}, {largest}}},
		{nn.Grid{{0}}, nn.Grid{{largest, largest}}, nn.Grid{{1, 1}}},
	} {
		got, err := nn.MixAttentionValuesBackward(tc.weights, tc.values, tc.upstream)
		if got.Weights != nil || got.Values != nil || !errors.Is(err, nn.ErrMixAttentionValues) {
			t.Fatalf("invalid backward returned partial data or wrong error: %v %v", got, err)
		}
	}
	weights, values := nn.Grid{{1}, {largest}}, nn.Grid{{0}}
	if _, err := nn.MixAttentionValuesBackward(weights, values, nn.Grid{{1}, {2}}); !errors.Is(err, nn.ErrMixAttentionValues) {
		t.Fatalf("expected late dV overflow: %v", err)
	}
	got, err := nn.MixAttentionValuesBackward(weights, values, nn.Grid{{1}, {0}})
	if err != nil {
		t.Fatal(err)
	}
	checkMixGrid(t, got.Weights, nn.Grid{{0}, {0}}, 0)
	checkMixGrid(t, got.Values, nn.Grid{{1}}, 0)
}

func mixTestGrid(rows, columns int) nn.Grid {
	result := make(nn.Grid, rows)
	for i := range result {
		result[i] = make([]float64, columns)
	}
	return result
}

func TestMixAttentionValuesWorkAndRounding(t *testing.T) {
	weights, values := mixTestGrid(256, 256), mixTestGrid(256, 16)
	if got, err := nn.MixAttentionValues(weights, values); err != nil || len(got) != 256 || len(got[0]) != 16 {
		t.Fatalf("exact forward budget failed: %v", err)
	}
	if got, err := nn.MixAttentionValuesBackward(weights, values, mixTestGrid(256, 16)); err != nil || len(got.Weights) != 256 || len(got.Values) != 256 {
		t.Fatalf("exact backward budget failed: %v", err)
	}
	for _, dims := range [][3]int{{257, 1, 1}, {1, 257, 1}, {1, 1, 257}, {256, 256, 17}} {
		p, v := mixTestGrid(dims[0], dims[1]), mixTestGrid(dims[1], dims[2])
		if got, err := nn.MixAttentionValues(p, v); got != nil || !errors.Is(err, nn.ErrMixAttentionValues) {
			t.Fatalf("accepted over-budget forward dimensions %v", dims)
		}
		if got, err := nn.MixAttentionValuesBackward(p, v, mixTestGrid(dims[0], dims[2])); got.Weights != nil || got.Values != nil || !errors.Is(err, nn.ErrMixAttentionValues) {
			t.Fatalf("accepted over-budget backward dimensions %v", dims)
		}
	}
	tiny := math.Ldexp(1, -27)
	out, err := nn.MixAttentionValues(nn.Grid{{1, 1 + tiny}}, nn.Grid{{-1}, {1 - tiny}})
	if err != nil || len(out) != 1 || len(out[0]) != 1 || math.Float64bits(out[0][0]) != 0 {
		t.Fatalf("separate product rounding failed: %v %v", out, err)
	}
	gradient, err := nn.MixAttentionValuesBackward(nn.Grid{{0}}, nn.Grid{{-1, 1 - tiny}}, nn.Grid{{1, 1 + tiny}})
	if err != nil || len(gradient.Weights) != 1 || len(gradient.Weights[0]) != 1 || math.Float64bits(gradient.Weights[0][0]) != 0 {
		t.Fatalf("separate dP product rounding failed: %v %v", gradient, err)
	}
}

// Contract in feature-first order to derive the scalar objective directly.
func mixReference(weights, values nn.Grid) nn.Grid {
	context := mixTestGrid(len(weights), len(values[0]))
	for feature := range values[0] {
		for key, row := range values {
			for query := range weights {
				context[query][feature] += weights[query][key] * row[feature]
			}
		}
	}
	return context
}

func TestMixAttentionValuesIndependentProperties(t *testing.T) {
	random := rand.New(rand.NewSource(1307))
	values := func(rows, depth int) nn.Grid {
		grid := mixTestGrid(rows, depth)
		for _, row := range grid {
			for j := range row {
				row[j] = 4*random.Float64() - 2
			}
		}
		return grid
	}
	checked, largestDrift := 0, 0.0
	for trial := 0; trial < 128; trial++ {
		q, k, d := 1+random.Intn(6), 1+random.Intn(7), 1+random.Intn(6)
		p, v, upstream := values(q, k), values(k, d), values(q, d)
		context, err := nn.MixAttentionValues(p, v)
		if err != nil {
			t.Fatal(err)
		}
		checkMixGrid(t, context, mixReference(p, v), 4e-15)
		gradient, err := nn.MixAttentionValuesBackward(p, v, upstream)
		if err != nil {
			t.Fatal(err)
		}
		loss := func() float64 {
			result := 0.0
			for i, row := range mixReference(p, v) {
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
		compare(p, gradient.Weights)
		compare(v, gradient.Values)
		for _, grid := range []nn.Grid{upstream, gradient.Weights, gradient.Values} {
			for _, row := range grid {
				for j := range row {
					row[j] *= -0.5
				}
			}
		}
		scaled, err := nn.MixAttentionValuesBackward(p, v, upstream)
		if err != nil {
			t.Fatal(err)
		}
		checkMixGrid(t, scaled.Weights, gradient.Weights, 0)
		checkMixGrid(t, scaled.Values, gradient.Values, 0)
	}
	t.Logf("128 seeded shapes, %d finite differences, maximum absolute error %.9g", checked, largestDrift)
}
