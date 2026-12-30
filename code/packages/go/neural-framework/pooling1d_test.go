package neuralframework_test

import (
	"errors"
	"math"
	"math/rand"
	"sort"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func TestGlobalMaxPool1DFirstMaximum(t *testing.T) {
	negativeZero := math.Copysign(0, -1)
	cases := []struct {
		name     string
		values   []float64
		upstream float64
		winner   int
	}{
		{"singleton", []float64{-4}, 9, 0},
		{"repeated negative maximum", []float64{-9, -4, -6, -4}, -2, 1},
		{"strictly increasing", []float64{1, 2, 4, 8}, 3, 3},
		{"first positive zero", []float64{0, negativeZero}, negativeZero, 0},
		{"first negative zero", []float64{-1, negativeZero, 0}, negativeZero, 1},
		{"subnormal maximum", []float64{-1, math.SmallestNonzeroFloat64, 0}, math.SmallestNonzeroFloat64, 1},
		{"extreme finite maximum", []float64{-math.MaxFloat64, math.MaxFloat64, math.MaxFloat64}, math.MaxFloat64, 1},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := nn.GlobalMaxPool1D(tc.values)
			if err != nil || got.Index() != tc.winner || math.Float64bits(got.Value()) != math.Float64bits(tc.values[tc.winner]) {
				t.Fatalf("want index %d and value %v, got %d and %v: %v", tc.winner, tc.values[tc.winner], got.Index(), got.Value(), err)
			}
			assertPoolGradient(t, got, len(tc.values), tc.winner, tc.upstream)
		})
	}
}

func assertPoolGradient(t *testing.T, result nn.GlobalMaxPool1DResult, n, winner int, upstream float64) {
	t.Helper()
	got, err := nn.GlobalMaxPool1DBackward(result, upstream)
	if err != nil || len(got) != n {
		t.Fatalf("want %d gradient values, got %v: %v", n, got, err)
	}
	for index, value := range got {
		want := 0.0
		if index == winner {
			want = upstream
		}
		if math.Float64bits(value) != math.Float64bits(want) {
			t.Fatalf("gradient[%d] bits %#x, want %#x", index, math.Float64bits(value), math.Float64bits(want))
		}
	}
}

func TestGlobalMaxPool1DOwnership(t *testing.T) {
	input := []float64{1, 5, 2}
	result, err := nn.GlobalMaxPool1D(input)
	if err != nil {
		t.Fatal(err)
	}
	if input[0] != 1 || input[1] != 5 || input[2] != 2 {
		t.Fatal("pooling changed its input")
	}
	input[1] = -8
	if result.Value() != 5 || result.Index() != 1 {
		t.Fatal("stored result changed after the caller reused its input")
	}
	first, err := nn.GlobalMaxPool1DBackward(result, 3)
	if err != nil {
		t.Fatal(err)
	}
	first[0], first[1], first[2] = 42, 42, 42
	assertPoolGradient(t, result, 3, 1, -4)
}

func TestGlobalMaxPool1DRefusalsAndCap(t *testing.T) {
	for _, input := range [][]float64{nil, {}, {1, math.NaN()}, {math.Inf(1), math.Inf(1)}, {5, math.Inf(-1)}, make([]float64, 65537)} {
		got, err := nn.GlobalMaxPool1D(input)
		if got != (nn.GlobalMaxPool1DResult{}) || !errors.Is(err, nn.ErrGlobalMaxPool1D) {
			t.Fatalf("rejected length %d returned a result or wrong error: %v", len(input), err)
		}
	}
	input := make([]float64, 65536)
	input[len(input)-1] = 1
	result, err := nn.GlobalMaxPool1D(input)
	if err != nil || result.Index() != len(input)-1 {
		t.Fatalf("maximum supported shape failed: %d %v", result.Index(), err)
	}
	assertPoolGradient(t, result, len(input), len(input)-1, -1)
	for _, upstream := range []float64{math.NaN(), math.Inf(1), math.Inf(-1)} {
		if gradient, err := nn.GlobalMaxPool1DBackward(result, upstream); gradient != nil || !errors.Is(err, nn.ErrGlobalMaxPool1D) {
			t.Fatalf("rejected upstream returned a gradient or wrong error: %v", err)
		}
	}
	if gradient, err := nn.GlobalMaxPool1DBackward(nn.GlobalMaxPool1DResult{}, 1); gradient != nil || !errors.Is(err, nn.ErrGlobalMaxPool1D) {
		t.Fatalf("zero-value result routed a gradient or returned wrong error: %v", err)
	}
}

// Sort original indices by value and preserve their order on equal values.
// This independent reference also defines the value used by finite differences.
func poolReference(input []float64) int {
	order := make([]int, len(input))
	for i := range order {
		order[i] = i
	}
	sort.SliceStable(order, func(i, j int) bool { return input[order[i]] > input[order[j]] })
	return order[0]
}

func comparePoolReference(t *testing.T, input []float64, upstream float64) {
	t.Helper()
	result, err := nn.GlobalMaxPool1D(input)
	valid := len(input) != 0
	for _, value := range input {
		valid = valid && !math.IsInf(value, 0) && !math.IsNaN(value)
	}
	if !valid {
		if !errors.Is(err, nn.ErrGlobalMaxPool1D) || result != (nn.GlobalMaxPool1DResult{}) {
			t.Fatalf("invalid feature map returned a result: %v", err)
		}
		return
	}
	winner := poolReference(input)
	if err != nil || result.Index() != winner || math.Float64bits(result.Value()) != math.Float64bits(input[winner]) {
		t.Fatalf("reference winner %d, got %d/value %v: %v", winner, result.Index(), result.Value(), err)
	}
	if math.IsNaN(upstream) || math.IsInf(upstream, 0) {
		if gradient, err := nn.GlobalMaxPool1DBackward(result, upstream); gradient != nil || !errors.Is(err, nn.ErrGlobalMaxPool1D) {
			t.Fatalf("invalid derivative returned a gradient: %v", err)
		}
		return
	}
	assertPoolGradient(t, result, len(input), winner, upstream)
}

func TestGlobalMaxPool1DReferenceProperties(t *testing.T) {
	random := rand.New(rand.NewSource(61))
	checks := 0
	maxDelta := 0.0
	for trial := 0; trial < 256; trial++ {
		input := make([]float64, 1+random.Intn(32))
		for i := range input {
			input[i] = float64(random.Intn(13)-6) / 8
		}
		upstream := 2*random.Float64() - 1
		comparePoolReference(t, input, upstream)

		// Give the finite-difference point a strict margin before perturbing it.
		input[random.Intn(len(input))] = 1.5
		result, err := nn.GlobalMaxPool1D(input)
		if err != nil {
			t.Fatal(err)
		}
		gradient, err := nn.GlobalMaxPool1DBackward(result, upstream)
		if err != nil {
			t.Fatal(err)
		}
		const epsilon = 1e-6
		for i, original := range input {
			input[i] = original + epsilon
			above := upstream * input[poolReference(input)]
			input[i] = original - epsilon
			below := upstream * input[poolReference(input)]
			input[i] = original
			checks++
			delta := math.Abs(gradient[i] - (above-below)/(2*epsilon))
			if delta > 3e-9 || math.IsNaN(delta) {
				t.Fatalf("trial %d coordinate %d derivative drift %.9g", trial, i, delta)
			}
			maxDelta = math.Max(maxDelta, delta)
		}
	}
	t.Logf("256 seeded feature maps, %d finite differences, max absolute error %.9g", checks, maxDelta)
}

func FuzzGlobalMaxPool1D(f *testing.F) {
	f.Add([]byte{1, 2, 2, 1}, math.Float64bits(-2))
	f.Add([]byte{251, 0}, math.Float64bits(math.Copysign(0, -1)))
	f.Add([]byte{1, 255}, math.Float64bits(4))
	f.Add([]byte{3, 4}, math.Float64bits(math.Inf(-1)))
	f.Add([]byte{}, math.Float64bits(1))
	f.Fuzz(func(t *testing.T, data []byte, upstreamBits uint64) {
		if len(data) > 64 {
			return
		}
		input := make([]float64, len(data))
		for i, raw := range data {
			switch raw {
			case 251:
				input[i] = math.Copysign(0, -1)
			case 252:
				input[i] = math.SmallestNonzeroFloat64
			case 253:
				input[i] = math.Inf(-1)
			case 254:
				input[i] = math.Inf(1)
			case 255:
				input[i] = math.NaN()
			default:
				input[i] = float64(int8(raw)) / 8
			}
		}
		comparePoolReference(t, input, math.Float64frombits(upstreamBits))
	})
}
