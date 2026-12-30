package neuralframework_test

import (
	"errors"
	"math"
	"math/rand"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

// The scalar oracle walks physical window coordinates directly, with
// reversed taps and a bias-first sum. Its small-valued cases avoid
// intermediate overflow and allow harmless binary64 rounding drift.
func referenceConv2D(shape nn.Conv2DShape, input, kernel, bias []float64) []float64 {
	var result []float64
	for b := 0; b < shape.Batch; b++ {
		for y := 0; y+shape.KernelHeight <= shape.InputHeight; y += shape.StrideHeight {
			for x := 0; x+shape.KernelWidth <= shape.InputWidth; x += shape.StrideWidth {
				for co, seed := range bias {
					value := seed
					for dy := shape.KernelHeight - 1; dy >= 0; dy-- {
						for dx := shape.KernelWidth - 1; dx >= 0; dx-- {
							for ci := shape.InputChannels - 1; ci >= 0; ci-- {
								source := (((b*shape.InputHeight+y+dy)*shape.InputWidth+x+dx)*shape.InputChannels + ci)
								weight := (((dy*shape.KernelWidth+dx)*shape.InputChannels+ci)*shape.OutputChannels + co)
								value += input[source] * kernel[weight]
							}
						}
					}
					result = append(result, value)
				}
			}
		}
	}
	return result
}

func conv2DDifference(shape nn.Conv2DShape, input, kernel, bias, upstream, row []float64, i int) float64 {
	loss := func() float64 {
		var result float64
		for j, output := range referenceConv2D(shape, input, kernel, bias) {
			result += output * upstream[j]
		}
		return result
	}
	const step = 1.0 / (1 << 17)
	position := row[i]
	row[i] = position + step
	above := loss()
	row[i] = position - step
	below := loss()
	row[i] = position
	return (above - below) / (2 * step)
}

func requireConv2DMatch(t testing.TB, output, expected []float64, tolerance float64) {
	t.Helper()
	if len(output) != len(expected) {
		t.Fatalf("output length %d, want %d", len(output), len(expected))
	}
	for i, got := range output {
		if !(math.Abs(got-expected[i]) <= tolerance) {
			t.Fatalf("coordinate %d=%g, want %g", i, got, expected[i])
		}
	}
}

func conv2DRows(shape nn.Conv2DShape, next func() float64) (input, kernel, bias []float64) {
	input = make([]float64, shape.Batch*shape.InputHeight*shape.InputWidth*shape.InputChannels)
	kernel = make([]float64, shape.KernelHeight*shape.KernelWidth*shape.InputChannels*shape.OutputChannels)
	bias = make([]float64, shape.OutputChannels)
	for _, row := range [][]float64{input, kernel, bias} {
		for i := range row {
			row[i] = next()
		}
	}
	return input, kernel, bias
}

func TestConv2DIndependentCentralDifferences(t *testing.T) {
	rng := rand.New(rand.NewSource(20853))
	next := func() float64 { return rng.Float64()*2 - 1 }
	var coordinates int
	var maxDrift float64
	for setting := 0; setting < 96; setting++ {
		h, w := rng.Intn(4)+1, rng.Intn(5)+1
		shape := nn.Conv2DShape{
			Batch: rng.Intn(2) + 1, InputHeight: h, InputWidth: w, InputChannels: rng.Intn(3) + 1,
			KernelHeight: rng.Intn(h) + 1, KernelWidth: rng.Intn(w) + 1, OutputChannels: rng.Intn(4) + 1,
			StrideHeight: rng.Intn(2) + 1, StrideWidth: rng.Intn(2) + 1,
		}
		input, kernel, bias := conv2DRows(shape, next)
		want := referenceConv2D(shape, input, kernel, bias)
		layer, err := nn.NewConv2D(shape, kernel, bias)
		if err != nil {
			t.Fatal(err)
		}
		output, err := layer.Forward(input)
		if err != nil {
			t.Fatal(err)
		}
		requireConv2DMatch(t, output, want, 4e-14)
		upstream := make([]float64, len(output))
		for i := range upstream {
			upstream[i] = next()
		}
		gradient, err := layer.Backward(input, upstream)
		if err != nil {
			t.Fatal(err)
		}
		primal := [][]float64{input, kernel, bias}
		actual := [][]float64{gradient.Input, gradient.Kernel, gradient.Bias}
		for slot, row := range primal {
			if len(actual[slot]) != len(row) {
				t.Fatalf("gradient operand %d has wrong length", slot)
			}
			for i := range row {
				expect := conv2DDifference(shape, input, kernel, bias, upstream, row, i)
				drift := math.Abs(actual[slot][i] - expect)
				if !(drift <= 1e-7) {
					t.Fatalf("setting %d, operand %d coordinate %d = %g, want %g", setting, slot, i, actual[slot][i], expect)
				}
				maxDrift = math.Max(maxDrift, drift)
				coordinates++
			}
		}
	}
	t.Logf("96 independent settings, %d derivative coordinates, maximum drift %.3g", coordinates, maxDrift)
}

func FuzzConv2D(f *testing.F) {
	for mode := byte(0); mode < 6; mode++ {
		f.Add(byte(83), mode, []byte{50, 120, 140, 250, 2, 220})
	}
	f.Add(byte(0), byte(0), []byte{})
	f.Add(byte(255), byte(0), []byte{0, 128, 255})
	f.Fuzz(func(t *testing.T, geometry, mode byte, payload []byte) {
		h, w := int(geometry%3)+1, int((geometry>>2)%4)+1
		shape := nn.Conv2DShape{
			Batch: int(geometry>>7) + 1, InputHeight: h, InputWidth: w, InputChannels: int((geometry>>4)%3) + 1,
			KernelHeight: int((geometry>>3)%byte(h)) + 1, KernelWidth: int((geometry>>5)%byte(w)) + 1,
			OutputChannels: int((geometry>>6)%3) + 1, StrideHeight: int(geometry&1) + 1, StrideWidth: int((geometry>>1)&1) + 1,
		}
		at := 0
		next := func() float64 {
			if len(payload) == 0 {
				return 0
			}
			value := float64(int8(payload[at])) / 64
			at = (at + 1) % len(payload)
			return value
		}
		input, kernel, bias := conv2DRows(shape, next)
		switch mode % 6 {
		case 1:
			kernel = kernel[:len(kernel)-1]
		case 2:
			bias[len(bias)-1] = math.Inf(-1)
		case 3:
			shape.StrideWidth = 0
		}
		layer, err := nn.NewConv2D(shape, kernel, bias)
		if mode%6 >= 1 && mode%6 <= 3 {
			if layer != nil || !errors.Is(err, nn.ErrConv2D) {
				t.Fatalf("corrupt block accepted: %v", err)
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		if mode%6 == 4 {
			input[len(input)-1] = math.NaN()
			if output, err := layer.Forward(input); output != nil || !errors.Is(err, nn.ErrConv2D) {
				t.Fatalf("nonfinite input accepted: %v, %v", output, err)
			}
			return
		}
		output, err := layer.Forward(input)
		if err != nil {
			t.Fatal(err)
		}
		requireConv2DMatch(t, output, referenceConv2D(shape, input, kernel, bias), 1e-14)
		upstream := make([]float64, len(output))
		for i := range upstream {
			upstream[i] = next()
		}
		if mode%6 == 5 {
			bad := append([]float64(nil), upstream...)
			bad[len(bad)-1] = math.Inf(1)
			gradient, err := layer.Backward(input, bad)
			requireConv2DRefusal(t, gradient, err)
		}
		gradient, err := layer.Backward(input, upstream)
		if err != nil {
			t.Fatal(err)
		}
		primal := [][]float64{input, kernel, bias}
		actual := [][]float64{gradient.Input, gradient.Kernel, gradient.Bias}
		for slot, row := range primal {
			selected := (int(geometry) + int(mode) + slot) % len(row)
			expect := conv2DDifference(shape, input, kernel, bias, upstream, row, selected)
			if !(math.Abs(actual[slot][selected]-expect) <= 1e-8) {
				t.Fatalf("operand %d coordinate %d = %g, want %g", slot, selected, actual[slot][selected], expect)
			}
		}
	})
}
