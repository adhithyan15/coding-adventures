package neuralframework

import (
	"encoding/json"
	"errors"
	"math"
	"math/rand"
	"os"
	"reflect"
	"testing"
)

func TestResidualLayerNormNN14Fixture(t *testing.T) {
	var fixture struct {
		Normalization struct {
			Epsilon     float64
			Gamma, Beta []float64
		}
		Expected struct {
			Rows []struct {
				Input     []float64
				Attention []float64                  `json:"projected_attention"`
				Norm      struct{ Output []float64 } `json:"layer_norm"`
			}
		}
		Tolerance float64 `json:"absolute_tolerance"`
	}
	content, err := os.ReadFile("../../../specs/fixtures/multi-head-attention-v1/labs/00-two-head-causal-add-norm.json")
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(content, &fixture); err != nil {
		t.Fatal(err)
	}
	m := fixture.Normalization
	if len(fixture.Expected.Rows) != 3 {
		t.Fatal("incomplete NN14 fixture")
	}
	for _, row := range fixture.Expected.Rows {
		result, err := ResidualLayerNormRow(row.Input, row.Attention, m.Gamma, m.Beta, m.Epsilon)
		if err != nil {
			t.Fatal(err)
		}
		for i, value := range result.Values() {
			if math.Abs(value-row.Norm.Output[i]) > fixture.Tolerance {
				t.Fatalf("NN14 output %v", result.Values())
			}
		}
	}
}

func TestResidualLayerNormOwnershipAndFaults(t *testing.T) {
	values := []float64{1, 2, 4}
	gamma := []float64{0.5, 1, 1.25}
	beta := []float64{-0.1, 0.2, 0.3}
	upstream := []float64{2, -3, 1}
	result, err := ResidualLayerNormRow(values, values, gamma, beta, 0.25)
	if err != nil {
		t.Fatal(err)
	}
	expected, err := ResidualLayerNormRowBackward(result, upstream)
	if err != nil {
		t.Fatal(err)
	}
	actual := result.Values()
	got := result.Values()
	got[0] = 42
	values[1], gamma[1], beta[1] = 100, 100, 100
	if !reflect.DeepEqual(actual, result.Values()) {
		t.Fatal("caller mutated output")
	}
	retry, err := ResidualLayerNormRowBackward(result, upstream)
	if err != nil || !reflect.DeepEqual(expected, retry) {
		t.Fatalf("caller mutated tape: %v", err)
	}
	retry.Residual[0] = 42
	retry.Beta[0] = 42
	if retry.Branch[0] != expected.Branch[0] || upstream[0] != 2 {
		t.Fatal("gradient aliases")
	}

	for _, back := range [][]float64{{}, {2, 3, math.Inf(1)}, {2, 3, math.NaN()}} {
		bad, err := ResidualLayerNormRowBackward(result, back)
		if !errors.Is(err, ErrResidualLayerNorm) || bad.Residual != nil || bad.Beta != nil {
			t.Fatalf("bad upstream returned %+v %v", bad, err)
		}
	}
	if _, err := ResidualLayerNormRowBackward(ResidualLayerNormResult{}, upstream); !errors.Is(err, ErrResidualLayerNorm) {
		t.Fatal("invalid zero tape")
	}
	again, err := ResidualLayerNormRowBackward(result, upstream)
	if err != nil || !reflect.DeepEqual(expected, again) {
		t.Fatal("retry failed")
	}
}

func TestResidualLayerNormEdges(t *testing.T) {
	offset := math.Ldexp(1, 52)
	row := []float64{offset, offset + 1}
	ones, zero := []float64{1, 1}, []float64{0, 0}
	shifted, err := ResidualLayerNormRow(row, zero, ones, zero, 0.25)
	if err != nil || !reflect.DeepEqual(shifted.Values(), []float64{-0.5 / math.Sqrt(0.5), 0.5 / math.Sqrt(0.5)}) {
		t.Fatalf("large common shift: %v %v", shifted.Values(), err)
	}
	negativeZero := math.Copysign(0, -1)
	single, err := ResidualLayerNormRow([]float64{1}, []float64{2}, []float64{math.MaxFloat64}, []float64{negativeZero}, math.SmallestNonzeroFloat64)
	if err != nil || math.Float64bits(single.Values()[0]) != math.Float64bits(negativeZero) {
		t.Fatal("singleton output")
	}
	dx, err := ResidualLayerNormRowBackward(single, []float64{math.MaxFloat64})
	if err != nil || math.Float64bits(dx.Residual[0]) != 0 || math.Float64bits(dx.Gamma[0]) != 0 || dx.Beta[0] != math.MaxFloat64 {
		t.Fatal("singleton adjoint")
	}
	constant, err := ResidualLayerNormRow(zero, zero, []float64{math.MaxFloat64, 1}, zero, 0.25)
	if err != nil {
		t.Fatal(err)
	}
	if result, err := ResidualLayerNormRowBackward(constant, []float64{2, 1}); !errors.Is(err, ErrResidualLayerNorm) || result.Branch != nil {
		t.Fatal("overflowing backward was published")
	}
}

func TestResidualLayerNormFiniteDifferences(t *testing.T) {
	rng := rand.New(rand.NewSource(822501))
	maximum := 0.0
	coordinates := 0
	for iteration := 0; iteration < 128; iteration++ {
		n := iteration%8 + 1
		var input [5][]float64
		for j := range input {
			input[j] = make([]float64, n)
			for i := range input[j] {
				input[j][i] = 2*rng.Float64() - 1
			}
		}
		const eps = 0.375
		result, err := ResidualLayerNormRow(input[0], input[1], input[2], input[3], eps)
		if err != nil {
			t.Fatal(err)
		}
		gradients, err := ResidualLayerNormRowBackward(result, input[4])
		if err != nil {
			t.Fatal(err)
		}
		exact := [][]float64{gradients.Residual, gradients.Branch, gradients.Gamma, gradients.Beta}
		oracle := func() float64 {
			mean := 0.0
			for i := range input[0] {
				mean += input[0][i] + input[1][i]
			}
			mean /= float64(n)
			variance := 0.0
			for i := range input[0] {
				z := input[0][i] + input[1][i] - mean
				variance += z * z
			}
			d := math.Sqrt(variance/float64(n) + eps)
			y := 0.0
			for i := range input[0] {
				y += input[4][i] * (input[2][i]*(input[0][i]+input[1][i]-mean)/d + input[3][i])
			}
			return y
		}
		const h = 1e-5
		for coordinate, values := range input[:4] {
			for i, value := range values {
				values[i] = value + h
				plus := oracle()
				values[i] = value - h
				minus := oracle()
				values[i] = value
				maximum = math.Max(maximum, math.Abs(exact[coordinate][i]-(plus-minus)/(2*h)))
				coordinates++
			}
		}
	}
	if maximum > 3e-9 {
		t.Fatal(maximum)
	}
	t.Logf("%d finite differences, max abs %g", coordinates, maximum)
}

func TestResidualLayerNormRejectsMismatchedAndUnsafeRows(t *testing.T) {
	one := []float64{1}
	for _, eps := range []float64{0, -1, math.NaN(), math.Inf(1)} {
		if result, err := ResidualLayerNormRow(one, one, one, one, eps); !errors.Is(err, ErrResidualLayerNorm) || result.Values() != nil {
			t.Fatal("bad epsilon")
		}
	}
	for _, row := range [][]float64{nil, {1, 2}, {math.NaN()}, {math.Inf(1)}, make([]float64, 257)} {
		if result, err := ResidualLayerNormRow(row, one, one, one, 1); !errors.Is(err, ErrResidualLayerNorm) || result.Values() != nil {
			t.Fatal("bad row")
		}
	}
	for _, row := range [][]float64{{math.MaxFloat64, math.MaxFloat64}, {math.MaxFloat64, -math.MaxFloat64}, {1e200, 0}} {
		two := []float64{1, 1}
		if result, err := ResidualLayerNormRow(row, row, two, two, 1); !errors.Is(err, ErrResidualLayerNorm) || result.Values() != nil {
			t.Fatal("overflowing row")
		}
	}
}
