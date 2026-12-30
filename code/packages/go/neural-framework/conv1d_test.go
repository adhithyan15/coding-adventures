package neuralframework_test

import (
	"errors"
	"math"
	"math/rand"
	"reflect"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func TestConv1DValidSharedAdjoints(t *testing.T) {
	input := []float64{1, 2, 4, 8}
	kernel := []float64{3, -2}
	upstream := []float64{2, -3, 5}
	output, err := nn.Conv1DValid(input, kernel, 0.5)
	if err != nil || !reflect.DeepEqual(output, []float64{-0.5, -1.5, -3.5}) {
		t.Fatalf("valid correlation output %v, err %v", output, err)
	}
	gradient, err := nn.Conv1DValidBackward(input, kernel, upstream)
	if err != nil || !reflect.DeepEqual(gradient.Input, []float64{6, -13, 21, -10}) ||
		!reflect.DeepEqual(gradient.Kernel, []float64{16, 32}) || gradient.Bias != 4 {
		t.Fatalf("shared gradients %+v, err %v", gradient, err)
	}
	output[0], gradient.Input[0], gradient.Kernel[0] = 100, 200, 300
	if !reflect.DeepEqual(input, []float64{1, 2, 4, 8}) ||
		!reflect.DeepEqual(kernel, []float64{3, -2}) || !reflect.DeepEqual(upstream, []float64{2, -3, 5}) {
		t.Fatal("returned result can mutate a borrowed input slice")
	}
	input[1], kernel[1], upstream[1] = 400, 500, 600
	if output[1] != -1.5 || gradient.Input[1] != -13 || gradient.Kernel[1] != 32 {
		t.Fatal("returned result changed when the caller reused an input buffer")
	}
}

func TestConv1DValidArithmeticBoundaries(t *testing.T) {
	// The exact product is slightly below 1. Round the product before
	// subtracting 1. A fused multiply-add yields a negative residual.
	left, right := 1.0+math.Ldexp(1, -27), 1.0-math.Ldexp(1, -27)
	output, err := nn.Conv1DValid([]float64{left}, []float64{right}, -1)
	if err != nil || len(output) != 1 || math.Float64bits(output[0]) != 0 {
		t.Fatalf("separately rounded result: %v, %v", output, err)
	}
	tiny := math.SmallestNonzeroFloat64
	output, err = nn.Conv1DValid([]float64{tiny}, []float64{1}, 0)
	if err != nil || len(output) != 1 || output[0] != tiny {
		t.Fatalf("subnormal result: %v, %v", output, err)
	}
	gradient, err := nn.Conv1DValidBackward([]float64{tiny}, []float64{tiny}, []float64{1})
	if err != nil || gradient.Input[0] != tiny || gradient.Kernel[0] != tiny || gradient.Bias != 1 {
		t.Fatalf("subnormal adjoints: %+v, %v", gradient, err)
	}
	gradient, err = nn.Conv1DValidBackward([]float64{1, 4, 9}, []float64{-2, 0.25, 3}, []float64{2})
	if err != nil || !reflect.DeepEqual(gradient.Input, []float64{-4, 0.5, 6}) ||
		!reflect.DeepEqual(gradient.Kernel, []float64{2, 8, 18}) || gradient.Bias != 2 {
		t.Fatalf("one output covering full input: %+v, %v", gradient, err)
	}
}

func TestConv1DValidInputValidation(t *testing.T) {
	max := math.MaxFloat64
	for _, tc := range []struct {
		name          string
		input, kernel []float64
		bias          float64
	}{
		{name: "empty input", kernel: []float64{1}},
		{name: "empty kernel", input: []float64{1}},
		{name: "kernel wider than input", input: []float64{1}, kernel: []float64{1, 1}},
		{name: "nonfinite input", input: []float64{math.NaN()}, kernel: []float64{1}},
		{name: "nonfinite kernel", input: []float64{1}, kernel: []float64{math.Inf(1)}},
		{name: "nonfinite bias", input: []float64{1}, kernel: []float64{1}, bias: math.Inf(-1)},
		{name: "late product overflow", input: []float64{0, max}, kernel: []float64{2}},
		{name: "late sum overflow", input: []float64{-max, max}, kernel: []float64{1}, bias: max},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if output, err := nn.Conv1DValid(tc.input, tc.kernel, tc.bias); output != nil || !errors.Is(err, nn.ErrConv1DValid) {
				t.Fatalf("invalid forward result %v, err %v", output, err)
			}
		})
	}
	for _, tc := range []struct {
		name                    string
		input, kernel, upstream []float64
	}{
		{name: "invalid dimensions", input: []float64{1}, kernel: []float64{1, 1}},
		{name: "short upstream", input: []float64{1, 2}, kernel: []float64{1}, upstream: []float64{1}},
		{name: "long upstream", input: []float64{1}, kernel: []float64{1}, upstream: []float64{1, 2}},
		{name: "nonfinite input", input: []float64{math.Inf(1)}, kernel: []float64{1}, upstream: []float64{1}},
		{name: "nonfinite kernel", input: []float64{1}, kernel: []float64{math.NaN()}, upstream: []float64{1}},
		{name: "nonfinite upstream", input: []float64{1}, kernel: []float64{1}, upstream: []float64{math.Inf(1)}},
		{name: "late input product overflow", input: []float64{1, 0}, kernel: []float64{max}, upstream: []float64{0, 2}},
		{name: "overlapping input sum overflow", input: []float64{0, 0, 0}, kernel: []float64{max, max}, upstream: []float64{1, 1}},
		{name: "late shared kernel product overflow", input: []float64{0, max}, kernel: []float64{0}, upstream: []float64{0, 2}},
		{name: "shared kernel sum overflow", input: []float64{max, max}, kernel: []float64{0}, upstream: []float64{1, 1}},
		{name: "bias sum overflow", input: []float64{0, 0}, kernel: []float64{0}, upstream: []float64{max, max}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			gradient, err := nn.Conv1DValidBackward(tc.input, tc.kernel, tc.upstream)
			if gradient.Input != nil || gradient.Kernel != nil || gradient.Bias != 0 || !errors.Is(err, nn.ErrConv1DValid) {
				t.Fatalf("invalid backward result %+v, err %v", gradient, err)
			}
		})
	}
}

func TestConv1DValidResourceLimits(t *testing.T) {
	// 32 taps across exactly 32768 windows reaches the per-call tap budget.
	kernel := make([]float64, 32)
	input := make([]float64, 32768+len(kernel)-1)
	if output, err := nn.Conv1DValid(input, kernel, 0); err != nil || len(output) != 32768 {
		t.Fatalf("max-work forward was refused or wrong length: %v", err)
	}
	if result, err := nn.Conv1DValidBackward(input, kernel, make([]float64, 32768)); err != nil || len(result.Input) != len(input) {
		t.Fatalf("max-work backward was refused or wrong length: %v", err)
	}
	for _, dims := range [][2]int{{len(input) + 1, len(kernel)}, {65537, 1}, {4097, 4097}} {
		x, k := make([]float64, dims[0]), make([]float64, dims[1])
		if output, err := nn.Conv1DValid(x, k, 0); output != nil || !errors.Is(err, nn.ErrConv1DValid) {
			t.Fatalf("accepted shape %v past contract: %v", dims, err)
		}
		if result, err := nn.Conv1DValidBackward(x, k, make([]float64, len(x)-len(k)+1)); result.Input != nil || !errors.Is(err, nn.ErrConv1DValid) {
			t.Fatalf("accepted backward shape %v past contract: %v", dims, err)
		}
	}
	for _, dims := range [][2]int{{65536, 1}, {4096, 4096}} {
		x, k := make([]float64, dims[0]), make([]float64, dims[1])
		if output, err := nn.Conv1DValid(x, k, 0); err != nil || len(output) != len(x)-len(k)+1 {
			t.Fatalf("allowed boundary %v was refused or wrong length: %v", dims, err)
		}
	}
}

// The objective evaluates bias and weighted outputs separately and traverses
// taps in reverse. It calls neither framework function under test.
func convObjective(input, kernel, upstream []float64, bias float64) float64 {
	value := 0.0
	for position, derivative := range upstream {
		independentOutput := 0.0
		for tap := len(kernel) - 1; tap >= 0; tap-- {
			independentOutput += input[position+tap] * kernel[tap]
		}
		value += independentOutput*derivative + bias*derivative
	}
	return value
}

func TestConv1DValidFiniteDifferencesAndLinearity(t *testing.T) {
	random := rand.New(rand.NewSource(1409))
	sample := func() float64 { return 4*random.Float64() - 2 }
	values := func(length int) []float64 {
		result := make([]float64, length)
		for i := range result {
			result[i] = sample()
		}
		return result
	}
	coordinateChecks := 0
	maxDrift := 0.0
	compare := func(want, got float64) {
		t.Helper()
		coordinateChecks++
		maxDrift = math.Max(maxDrift, math.Abs(got-want))
		if math.IsNaN(got) || math.Abs(got-want) > 3e-7*(1+math.Abs(want)) {
			t.Fatalf("want %.15g, got %.15g", want, got)
		}
	}
	for trial := 0; trial < 120; trial++ {
		n := random.Intn(11) + 1
		k := random.Intn(n) + 1
		input, kernel, upstream := values(n), values(k), values(n-k+1)
		bias := sample()
		gradient, err := nn.Conv1DValidBackward(input, kernel, upstream)
		if err != nil {
			t.Fatal(err)
		}
		const h = 1e-6
		check := func(samples, expected []float64) {
			for index, value := range samples {
				samples[index] = value + h
				plus := convObjective(input, kernel, upstream, bias)
				samples[index] = value - h
				minus := convObjective(input, kernel, upstream, bias)
				samples[index] = value
				compare((plus-minus)/(2*h), expected[index])
			}
		}
		check(input, gradient.Input)
		check(kernel, gradient.Kernel)
		compare((convObjective(input, kernel, upstream, bias+h)-convObjective(input, kernel, upstream, bias-h))/(2*h), gradient.Bias)

		second := values(len(upstream))
		other, err := nn.Conv1DValidBackward(input, kernel, second)
		if err != nil {
			t.Fatal(err)
		}
		for i := range second {
			second[i] = 0.25*upstream[i] - 2*second[i]
		}
		linear, err := nn.Conv1DValidBackward(input, kernel, second)
		if err != nil {
			t.Fatal(err)
		}
		for i, value := range linear.Input {
			compare(0.25*gradient.Input[i]-2*other.Input[i], value)
		}
		for i, value := range linear.Kernel {
			compare(0.25*gradient.Kernel[i]-2*other.Kernel[i], value)
		}
		compare(0.25*gradient.Bias-2*other.Bias, linear.Bias)
	}
	t.Logf("120 seeded shapes, %d coordinate comparisons, maximum absolute error %.9g", coordinateChecks, maxDrift)
}
