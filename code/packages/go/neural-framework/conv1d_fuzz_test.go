package neuralframework_test

import (
	"errors"
	"math"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func convFuzzValue(value byte) float64 {
	switch value {
	case 250:
		return math.Copysign(0, -1)
	case 251:
		return math.SmallestNonzeroFloat64
	case 252:
		return -math.MaxFloat64
	case 253:
		return math.MaxFloat64
	case 254:
		return math.Inf(1)
	case 255:
		return math.NaN()
	default:
		return float64(int8(value)) / 32
	}
}

func FuzzConv1DValid(f *testing.F) {
	f.Add([]byte{32, 64, 96}, []byte{32, 16}, []byte{32, 1}, byte(0))
	f.Add([]byte{251}, []byte{32}, []byte{251}, byte(250))
	f.Add([]byte{0, 253}, []byte{64}, []byte{0, 64}, byte(0))
	f.Add([]byte{0, 0}, []byte{0}, []byte{253, 253}, byte(0))
	f.Add([]byte{0, 0}, []byte{1}, []byte{254, 1}, byte(255))
	f.Add([]byte{1}, []byte{1, 1}, []byte{}, byte(0))
	f.Add([]byte{}, []byte{}, []byte{}, byte(0))
	f.Fuzz(func(t *testing.T, inputBytes, kernelBytes, derivativeBytes []byte, biasByte byte) {
		if len(inputBytes) > 24 || len(kernelBytes) > 24 || len(derivativeBytes) > 24 {
			return
		}
		decode := func(bytes []byte) ([]float64, bool) {
			values := make([]float64, len(bytes))
			valid := true
			for i, raw := range bytes {
				values[i] = convFuzzValue(raw)
				valid = valid && raw < 254
			}
			return values, valid
		}
		input, inputOK := decode(inputBytes)
		kernel, kernelOK := decode(kernelBytes)
		derivative, derivativeOK := decode(derivativeBytes)
		bias := convFuzzValue(biasByte)
		q := len(input) - len(kernel) + 1
		shapeOK := len(kernel) > 0 && q > 0 && inputOK && kernelOK
		wantOutputOK := shapeOK && biasByte < 254
		wantGradientOK := shapeOK && derivativeOK && len(derivative) == q
		var wantOutput, wantDX, wantDW []float64
		var wantDB float64
		finite := func(v float64) bool { return !math.IsInf(v, 0) && !math.IsNaN(v) }
		// Scalar oracle enumerates each gradient coordinate independently.
		// A given input index sees exactly those windows containing it.
		dot := func(start float64, a, b []float64) float64 {
			for i := range a {
				value := float64(a[i] * b[i])
				start = float64(start + value)
				if !finite(start) {
					return start
				}
			}
			return start
		}
		if wantOutputOK {
			wantOutput = make([]float64, q)
			for i := range wantOutput {
				wantOutput[i] = dot(bias, input[i:i+len(kernel)], kernel)
				wantOutputOK = wantOutputOK && finite(wantOutput[i])
			}
		}
		if wantGradientOK {
			wantDX = make([]float64, len(input))
			for i := range wantDX {
				for window, contribution := range derivative {
					tap := i - window
					if tap >= 0 && tap < len(kernel) {
						product := float64(contribution * kernel[tap])
						wantDX[i] = float64(wantDX[i] + product)
						wantGradientOK = wantGradientOK && finite(wantDX[i])
					}
				}
			}
			wantDW = make([]float64, len(kernel))
			for tap := range wantDW {
				wantDW[tap] = dot(0, derivative, input[tap:tap+q])
				wantGradientOK = wantGradientOK && finite(wantDW[tap])
			}
			for _, value := range derivative {
				wantDB = float64(wantDB + value)
				wantGradientOK = wantGradientOK && finite(wantDB)
			}
		}
		compare := func(want, actual []float64) {
			t.Helper()
			if len(want) != len(actual) {
				t.Fatalf("want %d values, got %d", len(want), len(actual))
			}
			for i, value := range want {
				if math.Float64bits(value) != math.Float64bits(actual[i]) {
					t.Fatalf("coordinate %d: want %.17g, got %.17g", i, value, actual[i])
				}
			}
		}
		output, err := nn.Conv1DValid(input, kernel, bias)
		if wantOutputOK {
			if err != nil {
				t.Fatal(err)
			}
			compare(wantOutput, output)
		} else if output != nil || !errors.Is(err, nn.ErrConv1DValid) {
			t.Fatal("invalid forward call exposed a result")
		}
		gradient, err := nn.Conv1DValidBackward(input, kernel, derivative)
		if wantGradientOK {
			if err != nil {
				t.Fatal(err)
			}
			compare(wantDX, gradient.Input)
			compare(wantDW, gradient.Kernel)
			if math.Float64bits(wantDB) != math.Float64bits(gradient.Bias) {
				t.Fatalf("bias: want %.17g, got %.17g", wantDB, gradient.Bias)
			}
		} else if gradient.Input != nil || gradient.Kernel != nil || gradient.Bias != 0 || !errors.Is(err, nn.ErrConv1DValid) {
			t.Fatal("invalid backward call exposed partial gradients")
		}
	})
}
