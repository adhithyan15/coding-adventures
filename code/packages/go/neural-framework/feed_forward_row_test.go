package neuralframework_test

import (
	"errors"
	"fmt"
	"math"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func feedForwardTestLayers() (nn.Layer, nn.Layer) {
	return nn.Layer{
			Activation: nn.ReLU,
			Weights:    nn.Grid{{1, 0, -2}, {2, 0, 1}},
			Biases:     []float64{0.5, 0, -1},
		}, nn.Layer{
			Activation: nn.Linear,
			Weights:    nn.Grid{{2, -1}, {5, 6}, {-3, 4}},
			Biases:     []float64{0.25, -0.5},
		}
}

func checkFFNVector(t *testing.T, got, want []float64, tolerance float64) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("length %d, want %d", len(got), len(want))
	}
	for i, value := range got {
		if math.IsNaN(value) || math.IsInf(value, 0) || math.Abs(value-want[i]) > tolerance {
			t.Fatalf("[%d] got %.17g, want %.17g", i, value, want[i])
		}
	}
}

func checkFFNGrid(t *testing.T, got, want nn.Grid, tolerance float64) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("rows %d, want %d", len(got), len(want))
	}
	for i, row := range got {
		checkFFNVector(t, row, want[i], tolerance)
	}
}

func TestFeedForwardRowBothKernels(t *testing.T) {
	first, second := feedForwardTestLayers()
	block, err := nn.NewFeedForwardRow(first, second)
	if err != nil {
		t.Fatal(err)
	}
	result, err := block.Forward([]float64{2, 1})
	if err != nil {
		t.Fatal(err)
	}
	checkFFNVector(t, result.Output(), []float64{9.25, -5}, 0)
	gradient, err := block.Backward(result, []float64{1.5, -2})
	if err != nil {
		t.Fatal(err)
	}
	checkFFNVector(t, gradient.Input, []float64{5, 10}, 0)
	checkFFNGrid(t, gradient.WeightGradients[0], nn.Grid{{10, 0, 0}, {5, 0, 0}}, 0)
	checkFFNGrid(t, gradient.WeightGradients[1], nn.Grid{{6.75, -9}, {0, 0}, {0, 0}}, 0)
	checkFFNVector(t, gradient.BiasGradients[0], []float64{5, 0, 0}, 0)
	checkFFNVector(t, gradient.BiasGradients[1], []float64{1.5, -2}, 0)
}

func TestFeedForwardRowOwnsPositionAndParameters(t *testing.T) {
	first, second := feedForwardTestLayers()
	block, err := nn.NewFeedForwardRow(first, second)
	if err != nil {
		t.Fatal(err)
	}
	first.Weights[0][0], first.Biases[0] = 91, 92
	second.Weights[0][0], second.Biases[0] = 93, 94
	input := []float64{2, 1}
	firstPosition, err := block.Forward(input)
	if err != nil {
		t.Fatal(err)
	}
	input[0], input[1] = 0, 2
	secondPosition, err := block.Forward(input)
	if err != nil {
		t.Fatal(err)
	}
	firstPosition.Output()[0] = 123
	checkFFNVector(t, firstPosition.Output(), []float64{9.25, -5}, 0)
	checkFFNVector(t, secondPosition.Output(), []float64{6.25, -1}, 0)

	upstream := []float64{1.5, -2}
	gradient, err := block.Backward(firstPosition, upstream)
	if err != nil {
		t.Fatal(err)
	}
	gradient.WeightGradients[0][0][0] = 100
	gradient.WeightGradients[1][0][0] = 101
	gradient.BiasGradients[0][0] = 102
	gradient.BiasGradients[1][0] = 103
	gradient.Input[0] = 104
	checkFFNVector(t, upstream, []float64{1.5, -2}, 0)
	repeated, err := block.Backward(firstPosition, upstream)
	if err != nil {
		t.Fatal(err)
	}
	checkFFNVector(t, repeated.Input, []float64{5, 10}, 0)
	checkFFNGrid(t, repeated.WeightGradients[0], nn.Grid{{10, 0, 0}, {5, 0, 0}}, 0)
	checkFFNGrid(t, repeated.WeightGradients[1], nn.Grid{{6.75, -9}, {0, 0}, {0, 0}}, 0)
	checkFFNVector(t, repeated.BiasGradients[0], []float64{5, 0, 0}, 0)
	checkFFNVector(t, repeated.BiasGradients[1], upstream, 0)

	first, second = feedForwardTestLayers()
	other, err := nn.NewFeedForwardRow(first, second)
	if err != nil {
		t.Fatal(err)
	}
	var zeroResult nn.FeedForwardRowResult
	var nilBlock *nn.FeedForwardRow
	for _, test := range []struct {
		block    *nn.FeedForwardRow
		result   nn.FeedForwardRowResult
		upstream []float64
	}{
		{block, zeroResult, upstream},
		{other, firstPosition, upstream},
		{nilBlock, firstPosition, upstream},
		{block, firstPosition, []float64{1}},
		{block, firstPosition, []float64{1, math.NaN()}},
	} {
		gradient, err := test.block.Backward(test.result, test.upstream)
		checkFFNBackwardRefusal(t, gradient, err)
	}
	for _, block := range []*nn.FeedForwardRow{nilBlock, {}} {
		result, err := block.Forward(input)
		if result.Output() != nil || !errors.Is(err, nn.ErrFeedForwardRow) {
			t.Fatalf("uninitialized block: result=%v err=%v", result.Output(), err)
		}
	}
	for _, invalid := range [][]float64{{0}, {0, math.Inf(1)}} {
		result, err := block.Forward(invalid)
		if result.Output() != nil || !errors.Is(err, nn.ErrFeedForwardRow) {
			t.Fatalf("invalid input: result=%v err=%v", result.Output(), err)
		}
	}
}

func checkFFNBackwardRefusal(t *testing.T, gradient nn.FeedForwardRowGradients, err error) {
	t.Helper()
	if !errors.Is(err, nn.ErrFeedForwardRow) || gradient.Input != nil ||
		gradient.WeightGradients[0] != nil || gradient.WeightGradients[1] != nil ||
		gradient.BiasGradients[0] != nil || gradient.BiasGradients[1] != nil {
		t.Fatalf("unclean backward refusal: gradients=%+v err=%v", gradient, err)
	}
}

func TestFeedForwardRowDoesNotRouteInactiveGradients(t *testing.T) {
	first := nn.Layer{Activation: nn.ReLU, Weights: nn.Grid{{-1, 0}}, Biases: []float64{math.Copysign(0, -1), -1}}
	second := nn.Layer{Activation: nn.Linear, Weights: nn.Grid{{math.MaxFloat64}, {math.MaxFloat64}}, Biases: []float64{0}}
	block, err := nn.NewFeedForwardRow(first, second)
	if err != nil {
		t.Fatal(err)
	}
	result, err := block.Forward([]float64{0})
	if err != nil {
		t.Fatal(err)
	}
	for _, upstream := range []float64{math.MaxFloat64, math.Copysign(0, -1)} {
		gradient, err := block.Backward(result, []float64{upstream})
		if err != nil {
			t.Fatal(err)
		}
		zeros := []float64{
			gradient.Input[0], gradient.BiasGradients[0][0], gradient.BiasGradients[0][1],
			gradient.WeightGradients[0][0][0], gradient.WeightGradients[0][0][1],
			gradient.WeightGradients[1][0][0], gradient.WeightGradients[1][1][0],
		}
		for _, zero := range zeros {
			if math.Float64bits(zero) != 0 {
				t.Fatalf("inactive route returned %x", math.Float64bits(zero))
			}
		}
		if math.Float64bits(gradient.BiasGradients[1][0]) != math.Float64bits(upstream) {
			t.Fatalf("second bias did not preserve the upstream value: %v", gradient)
		}
	}
}

func makeFFNLayer(inputs, outputs int, activation nn.Activation) nn.Layer {
	layer := nn.Layer{Activation: activation, Weights: make(nn.Grid, inputs), Biases: make([]float64, outputs)}
	for i := range layer.Weights {
		layer.Weights[i] = make([]float64, outputs)
	}
	return layer
}

func TestFeedForwardRowShapeAndWork(t *testing.T) {
	first, second := makeFFNLayer(128, 256, nn.ReLU), makeFFNLayer(256, 128, nn.Linear)
	block, err := nn.NewFeedForwardRow(first, second)
	if err != nil {
		t.Fatal(err)
	}
	position, err := block.Forward(make([]float64, 128))
	if err != nil || len(position.Output()) != 128 {
		t.Fatalf("exact work cap forward returned %d outputs, %v", len(position.Output()), err)
	}
	gradient, err := block.Backward(position, make([]float64, 128))
	if err != nil || len(gradient.Input) != 128 || len(gradient.WeightGradients[1]) != 256 {
		t.Fatalf("exact work cap backward: %v", err)
	}
	for _, dims := range [][3]int{{129, 256, 128}, {257, 1, 1}, {1, 257, 1}, {1, 1, 257}, {0, 1, 1}, {1, 0, 1}, {1, 1, 0}} {
		first, second := makeFFNLayer(dims[0], dims[1], nn.ReLU), makeFFNLayer(dims[1], dims[2], nn.Linear)
		if block, err := nn.NewFeedForwardRow(first, second); block != nil || !errors.Is(err, nn.ErrFeedForwardRow) {
			t.Fatalf("shape %v accepted: %v", dims, err)
		}
	}
	mutations := map[string]func(*nn.Layer, *nn.Layer){
		"first activation":  func(first, _ *nn.Layer) { first.Activation = nn.Linear },
		"second activation": func(_, second *nn.Layer) { second.Activation = nn.ReLU },
		"first ragged":      func(first, _ *nn.Layer) { first.Weights[1] = nil },
		"second ragged":     func(_, second *nn.Layer) { second.Weights[2] = []float64{0, 0, 0} },
		"disconnected":      func(_, second *nn.Layer) { second.Weights = second.Weights[:2] },
		"nonfinite kernel":  func(_, second *nn.Layer) { second.Weights[2][1] = math.NaN() },
		"nonfinite bias":    func(first, _ *nn.Layer) { first.Biases[2] = math.Inf(1) },
	}
	for name, mutate := range mutations {
		t.Run(name, func(t *testing.T) {
			first, second := feedForwardTestLayers()
			mutate(&first, &second)
			if block, err := nn.NewFeedForwardRow(first, second); block != nil || !errors.Is(err, nn.ErrFeedForwardRow) {
				t.Fatalf("invalid layer accepted: %v", err)
			}
		})
	}
}

func TestFeedForwardRowFiniteRefusals(t *testing.T) {
	max := math.MaxFloat64
	for _, test := range []struct {
		name                                string
		input, firstW, firstB, nextW, nextB float64
	}{
		{"first product", 2, max, 0, 1, 0},
		{"first bias sum", 1, max, max, 1, 0},
		{"second product", 1, 2, 0, max, 0},
		{"second bias sum", 1, 1, 0, max, max},
	} {
		t.Run(test.name, func(t *testing.T) {
			first := nn.Layer{Activation: nn.ReLU, Weights: nn.Grid{{test.firstW}}, Biases: []float64{test.firstB}}
			next := nn.Layer{Activation: nn.Linear, Weights: nn.Grid{{test.nextW}}, Biases: []float64{test.nextB}}
			block, err := nn.NewFeedForwardRow(first, next)
			if err != nil {
				t.Fatal(err)
			}
			result, err := block.Forward([]float64{test.input})
			if result.Output() != nil || !errors.Is(err, nn.ErrFeedForwardRow) {
				t.Fatalf("arithmetic overflow accepted: %v, %v", result.Output(), err)
			}
		})
	}
	for _, test := range []struct {
		name                         string
		input, firstW, firstB, nextW float64
	}{
		{"second parameter", max, 1, 0, 0},
		{"hidden cotangent", 1, 1, 0, max},
		{"first parameter", max, 0, 1, 1},
		{"input cotangent", 0, max, 1, 1},
	} {
		t.Run(test.name, func(t *testing.T) {
			first := nn.Layer{Activation: nn.ReLU, Weights: nn.Grid{{test.firstW}}, Biases: []float64{test.firstB}}
			next := nn.Layer{Activation: nn.Linear, Weights: nn.Grid{{test.nextW}}, Biases: []float64{0}}
			block, err := nn.NewFeedForwardRow(first, next)
			if err != nil {
				t.Fatal(err)
			}
			result, err := block.Forward([]float64{test.input})
			if err != nil {
				t.Fatal(err)
			}
			gradient, err := block.Backward(result, []float64{2})
			checkFFNBackwardRefusal(t, gradient, err)
			gradient, err = block.Backward(result, []float64{0})
			if err != nil {
				t.Fatal(err)
			}
			checkFFNVector(t, gradient.Input, []float64{0}, 0)
			checkFFNGrid(t, gradient.WeightGradients[0], nn.Grid{{0}}, 0)
			checkFFNGrid(t, gradient.WeightGradients[1], nn.Grid{{0}}, 0)
		})
	}
}

func TestFeedForwardRowArithmeticOrder(t *testing.T) {
	tiny := math.Ldexp(1, -27)
	for _, test := range []struct {
		first, second nn.Layer
		input         []float64
		want          float64
	}{
		{
			nn.Layer{Activation: nn.ReLU, Weights: nn.Grid{{-1}, {1 - tiny}}, Biases: []float64{tiny * tiny}},
			nn.Layer{Activation: nn.Linear, Weights: nn.Grid{{1}}, Biases: []float64{0}},
			[]float64{1, 1 + tiny}, tiny * tiny,
		},
		{
			nn.Layer{Activation: nn.ReLU, Weights: nn.Grid{{0, 0}}, Biases: []float64{1, 1 + tiny}},
			nn.Layer{Activation: nn.Linear, Weights: nn.Grid{{-1}, {1 - tiny}}, Biases: []float64{0}},
			[]float64{0}, 0,
		},
		{
			nn.Layer{Activation: nn.ReLU, Weights: nn.Grid{{math.MaxFloat64}, {-math.MaxFloat64}}, Biases: []float64{math.MaxFloat64}},
			nn.Layer{Activation: nn.Linear, Weights: nn.Grid{{1}}, Biases: []float64{0}},
			[]float64{1, 1}, math.MaxFloat64,
		},
	} {
		t.Run(fmt.Sprint(test.input, test.want), func(t *testing.T) {
			block, err := nn.NewFeedForwardRow(test.first, test.second)
			if err != nil {
				t.Fatal(err)
			}
			result, err := block.Forward(test.input)
			if err != nil {
				t.Fatal(err)
			}
			checkFFNVector(t, result.Output(), []float64{test.want}, 0)
		})
	}
}

func TestFeedForwardRowRejectsReplacedBlock(t *testing.T) {
	first, second := feedForwardTestLayers()
	block, err := nn.NewFeedForwardRow(first, second)
	if err != nil {
		t.Fatal(err)
	}
	result, err := block.Forward([]float64{2, 1})
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"same shape", "different shape", "zero"} {
		t.Run(name, func(t *testing.T) {
			original := *block
			defer func() { *block = original }()
			switch name {
			case "same shape":
				replacementFirst, replacementSecond := feedForwardTestLayers()
				replacementSecond.Weights[0][0] = -44
				replacement, err := nn.NewFeedForwardRow(replacementFirst, replacementSecond)
				if err != nil {
					t.Fatal(err)
				}
				*block = *replacement
			case "different shape":
				replacement, err := nn.NewFeedForwardRow(makeFFNLayer(1, 1, nn.ReLU), makeFFNLayer(1, 1, nn.Linear))
				if err != nil {
					t.Fatal(err)
				}
				*block = *replacement
			case "zero":
				*block = nn.FeedForwardRow{}
			}
			gradient, err := block.Backward(result, []float64{1.5, -2})
			checkFFNBackwardRefusal(t, gradient, err)
		})
	}
	copied := *block
	gradient, err := copied.Backward(result, []float64{1.5, -2})
	if err != nil {
		t.Fatal(err)
	}
	checkFFNVector(t, gradient.Input, []float64{5, 10}, 0)
}
