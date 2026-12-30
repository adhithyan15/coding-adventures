package neuralframework_test

import (
	"errors"
	"math"
	"math/rand"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

// referenceFFN evaluates the scalar forward objective without the framework.
// Traversing contractions in reverse also exercises a different loop order.
func referenceFFN(input []float64, first, second nn.Layer, upstream, output []float64) float64 {
	hidden := append([]float64(nil), first.Biases...)
	for i := len(input) - 1; i >= 0; i-- {
		for j := range hidden {
			hidden[j] += input[i] * first.Weights[i][j]
		}
	}
	var loss float64
	for k, bias := range second.Biases {
		value := bias
		for j := len(hidden) - 1; j >= 0; j-- {
			value += math.Max(0, hidden[j]) * second.Weights[j][k]
		}
		if output != nil {
			output[k] = value
		}
		loss += value * upstream[k]
	}
	return loss
}

func checkFeedForwardFiniteDifferences(t testing.TB, input []float64, first, second nn.Layer, upstream []float64) (int, float64) {
	t.Helper()
	// Keep all generated preactivations at a nonzero margin. The standalone
	// zero-branch test pins the defined derivative exactly at the kink.
	for j := range first.Biases {
		var dot float64
		for i, value := range input {
			dot += value * first.Weights[i][j]
		}
		if math.Abs(dot+first.Biases[j]) < 0.25 {
			first.Biases[j] += 0.5
		}
	}
	block, err := nn.NewFeedForwardRow(first, second)
	if err != nil {
		t.Fatal(err)
	}
	position, err := block.Forward(input)
	if err != nil {
		t.Fatal(err)
	}
	wantOutput := make([]float64, len(upstream))
	referenceFFN(input, first, second, upstream, wantOutput)
	output := position.Output()
	if len(output) != len(wantOutput) {
		t.Fatalf("wrong output width: %d", len(output))
	}
	for k, want := range wantOutput {
		if math.IsNaN(output[k]) || math.Abs(output[k]-want) > 1e-13 {
			t.Fatalf("output %d: %g versus %g", k, output[k], want)
		}
	}
	gradients, err := block.Backward(position, upstream)
	if err != nil {
		t.Fatal(err)
	}
	const delta = 1.0 / (1 << 16)
	var maxDrift float64
	var comparisons int
	checkRow := func(values, gradient []float64) {
		t.Helper()
		if len(gradient) != len(values) {
			t.Fatalf("gradient width %d, want %d", len(gradient), len(values))
		}
		for i, value := range values {
			values[i] = value + delta
			positive := referenceFFN(input, first, second, upstream, nil)
			values[i] = value - delta
			negative := referenceFFN(input, first, second, upstream, nil)
			values[i] = value
			want := (positive - negative) / (2 * delta)
			drift := math.Abs(gradient[i] - want)
			if math.IsNaN(drift) || drift > 1e-8 {
				t.Fatalf("gradient coordinate %d: %.17g versus %.17g", comparisons, gradient[i], want)
			}
			maxDrift = math.Max(maxDrift, drift)
			comparisons++
		}
	}
	checkRow(input, gradients.Input)
	for layer, parameters := range []nn.Layer{first, second} {
		if len(gradients.WeightGradients[layer]) != len(parameters.Weights) {
			t.Fatalf("layer %d wrong gradient row count", layer)
		}
		for i, weights := range parameters.Weights {
			checkRow(weights, gradients.WeightGradients[layer][i])
		}
		checkRow(parameters.Biases, gradients.BiasGradients[layer])
	}
	return comparisons, maxDrift
}

func ffSeedLayers(input, hidden, output int, next func() float64) ([]float64, nn.Layer, nn.Layer, []float64) {
	first, second := makeFFNLayer(input, hidden, nn.ReLU), makeFFNLayer(hidden, output, nn.Linear)
	position, upstream := make([]float64, input), make([]float64, output)
	fill := func(row []float64) {
		for i := range row {
			row[i] = next()
		}
	}
	fill(position)
	for _, layer := range []nn.Layer{first, second} {
		fill(layer.Biases)
		for _, row := range layer.Weights {
			fill(row)
		}
	}
	fill(upstream)
	return position, first, second, upstream
}

func TestFeedForwardRowNumericalProperties(t *testing.T) {
	rng := rand.New(rand.NewSource(20853))
	var comparisons int
	var maxDrift float64
	for setting := 0; setting < 128; setting++ {
		position, first, second, upstream := ffSeedLayers(rng.Intn(5)+1, rng.Intn(5)+1, rng.Intn(5)+1, func() float64 {
			return rng.Float64()*3 - 1.5
		})
		count, drift := checkFeedForwardFiniteDifferences(t, position, first, second, upstream)
		comparisons += count
		maxDrift = math.Max(maxDrift, drift)
	}
	t.Logf("128 seeded settings, %d independent central differences, maximum drift %.3g", comparisons, maxDrift)
}

func FuzzFeedForwardRow(f *testing.F) {
	for mode := byte(0); mode < 5; mode++ {
		f.Add(byte(2), byte(3), byte(1), mode, []byte{0, 255, 2, 5, 122, 145, 8, 16})
	}
	f.Add(byte(0), byte(0), byte(0), byte(0), []byte{})
	f.Fuzz(func(t *testing.T, i, h, o, mode byte, payload []byte) {
		var at int
		position, first, second, upstream := ffSeedLayers(int(i%5)+1, int(h%5)+1, int(o%5)+1, func() float64 {
			if len(payload) == 0 {
				return 0
			}
			value := float64(int8(payload[at])) / 64
			at = (at + 1) % len(payload)
			return value
		})
		switch mode % 5 {
		case 0:
			checkFeedForwardFiniteDifferences(t, position, first, second, upstream)
			return
		case 1:
			last := len(second.Weights) - 1
			second.Weights[last] = second.Weights[last][:len(second.Weights[last])-1]
		case 2:
			second.Biases[len(second.Biases)-1] = math.Inf(1)
		}
		block, err := nn.NewFeedForwardRow(first, second)
		if mode%5 == 1 || mode%5 == 2 {
			if block != nil || !errors.Is(err, nn.ErrFeedForwardRow) {
				t.Fatalf("corrupt block accepted: %v", err)
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		if mode%5 == 3 {
			position[len(position)-1] = math.NaN()
			result, err := block.Forward(position)
			if result.Output() != nil || !errors.Is(err, nn.ErrFeedForwardRow) {
				t.Fatalf("nonfinite position accepted: %v, %v", result.Output(), err)
			}
			return
		}
		result, err := block.Forward(position)
		if err != nil {
			t.Fatal(err)
		}
		last := len(upstream) - 1
		valid := upstream[last]
		upstream[last] = math.Inf(-1)
		gradient, err := block.Backward(result, upstream)
		checkFFNBackwardRefusal(t, gradient, err)
		upstream[last] = valid
		if _, err := block.Backward(result, upstream); err != nil {
			t.Fatalf("valid retry failed: %v", err)
		}
	})
}
