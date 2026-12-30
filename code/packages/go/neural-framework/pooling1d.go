package neuralframework

import "errors"

const maxGlobalPool1DLength = 1 << 16

// ErrGlobalMaxPool1D indicates an unsupported feature map, pooling result, or
// upstream derivative.
var ErrGlobalMaxPool1D = errors.New("global max pooling requires a bounded finite feature map and derivative")

// GlobalMaxPool1DResult records the first maximum of a feature map. It retains
// only the scalar value, the winning index and the original length.
// The zero value does not describe a completed forward pass.
type GlobalMaxPool1DResult struct {
	value  float64
	index  int
	length int
}

// Value returns the selected input value, including its sign when it is zero.
func (result GlobalMaxPool1DResult) Value() float64 { return result.value }

// Index returns the selected zero-based input index.
func (result GlobalMaxPool1DResult) Index() int { return result.index }

// GlobalMaxPool1D selects one maximum from a single feature map with 1–65,536
// finite values. A strict comparison retains the first index on a tie.
func GlobalMaxPool1D(input []float64) (GlobalMaxPool1DResult, error) {
	if len(input) == 0 || len(input) > maxGlobalPool1DLength {
		return GlobalMaxPool1DResult{}, ErrGlobalMaxPool1D
	}
	result := GlobalMaxPool1DResult{value: input[0], length: len(input)}
	for index, value := range input {
		if !finite(value) {
			return GlobalMaxPool1DResult{}, ErrGlobalMaxPool1D
		}
		if value > result.value {
			result.value, result.index = value, index
		}
	}
	return result, nil
}

// GlobalMaxPool1DBackward routes the finite upstream derivative to the winner
// of the corresponding forward pass. The other positions are positive zero.
// Each call returns a new gradient slice with the original feature-map length.
func GlobalMaxPool1DBackward(result GlobalMaxPool1DResult, upstream float64) ([]float64, error) {
	if result.length == 0 || !finite(upstream) {
		return nil, ErrGlobalMaxPool1D
	}
	gradient := make([]float64, result.length)
	gradient[result.index] = upstream
	return gradient, nil
}
