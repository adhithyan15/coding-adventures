package neuralframework

import "errors"

const (
	maxConv1DValidInput  = 1 << 16
	maxConv1DValidKernel = 1 << 12
	maxConv1DValidTaps   = 1 << 20
)

// ErrConv1DValid indicates an invalid valid-convolution shape, work budget,
// scalar input or nonfinite intermediate.
var ErrConv1DValid = errors.New("unsupported Conv1D shape, work budget, or nonfinite arithmetic")

// Conv1DGradients holds the adjoints for one input, its shared kernel and bias.
// The two slices are owned by the caller of Conv1DValidBackward.
type Conv1DGradients struct {
	Input  []float64
	Kernel []float64
	Bias   float64
}

func conv1DValidLength(input, kernel int) int {
	if kernel == 0 || kernel > input || input > maxConv1DValidInput || kernel > maxConv1DValidKernel {
		return 0
	}
	outputs := input - kernel + 1
	if outputs > maxConv1DValidTaps/kernel {
		return 0
	}
	return outputs
}

func finiteConv1DSlice(values []float64) bool {
	for _, value := range values {
		if !finite(value) {
			return false
		}
	}
	return true
}

func conv1DAddProduct(total, left, right float64) (float64, bool) {
	// Explicit conversion rounds the product before the addition on CPUs
	// that can otherwise contract the two operations into an FMA.
	product := float64(left * right)
	updated := float64(total + product)
	return updated, finite(product) && finite(updated)
}

// Conv1DValid applies a single shared affine kernel to each complete window
// of input at stride one. Taps stay in authored order, so this is the valid
// cross-correlation used by CNN layers. It returns a detached output slice.
func Conv1DValid(input, kernel []float64, bias float64) ([]float64, error) {
	windows := conv1DValidLength(len(input), len(kernel))
	if windows == 0 || !finite(bias) || !finiteConv1DSlice(input) || !finiteConv1DSlice(kernel) {
		return nil, ErrConv1DValid
	}
	output := make([]float64, windows)
	for position := range output {
		total := bias
		for tap, weight := range kernel {
			var ok bool
			total, ok = conv1DAddProduct(total, input[position+tap], weight)
			if !ok {
				return nil, ErrConv1DValid
			}
		}
		output[position] = total
	}
	return output, nil
}

// Conv1DValidBackward applies the adjoint to one upstream derivative per
// output. Every window contributes to the same kernel coordinates; an input
// position accumulates from every window that covers it. An error returns
// empty gradients, even if it occurs after some windows have accumulated.
func Conv1DValidBackward(input, kernel, upstream []float64) (Conv1DGradients, error) {
	windows := conv1DValidLength(len(input), len(kernel))
	if windows == 0 || len(upstream) != windows || !finiteConv1DSlice(input) ||
		!finiteConv1DSlice(kernel) || !finiteConv1DSlice(upstream) {
		return Conv1DGradients{}, ErrConv1DValid
	}
	gradient := Conv1DGradients{Input: make([]float64, len(input)), Kernel: make([]float64, len(kernel))}
	for position, derivative := range upstream {
		gradient.Bias = float64(gradient.Bias + derivative)
		if !finite(gradient.Bias) {
			return Conv1DGradients{}, ErrConv1DValid
		}
		for tap, weight := range kernel {
			index := position + tap
			dx, inputOK := conv1DAddProduct(gradient.Input[index], derivative, weight)
			dw, kernelOK := conv1DAddProduct(gradient.Kernel[tap], derivative, input[index])
			if !inputOK || !kernelOK {
				return Conv1DGradients{}, ErrConv1DValid
			}
			gradient.Input[index], gradient.Kernel[tap] = dx, dw
		}
	}
	return gradient, nil
}
