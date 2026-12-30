package neuralframework

import (
	"errors"
	"math"
)

const maxCrossEntropyLogits = 256

// ErrCrossEntropyLogits reports invalid row data or an unrepresentable loss.
var ErrCrossEntropyLogits = errors.New("invalid cross-entropy logit row or loss")

// CrossEntropyLogitsRow returns one row's negative log-likelihood and a fresh
// logit gradient. The caller supplies any batch or position reduction.
func CrossEntropyLogitsRow(logits []float64, target int) (float64, []float64, error) {
	if len(logits) == 0 || len(logits) > maxCrossEntropyLogits || target < 0 || target >= len(logits) {
		return 0, nil, ErrCrossEntropyLogits
	}

	pivot := 0
	for i, value := range logits {
		if !finite(value) {
			return 0, nil, ErrCrossEntropyLogits
		}
		if value > logits[pivot] {
			pivot = i
		}
	}
	maximum := logits[pivot]
	gap := maximum - logits[target]
	if !finite(gap) {
		return 0, nil, ErrCrossEntropyLogits
	}

	gradient := make([]float64, len(logits))
	var tail float64
	for i, value := range logits {
		if i != pivot {
			gradient[i] = math.Exp(value - maximum)
			tail += gradient[i]
		}
	}
	loss := gap + math.Log1p(tail)
	if !finite(loss) {
		return 0, nil, ErrCrossEntropyLogits
	}

	denominator := 1 + tail
	gradient[pivot] = 1
	for i, numerator := range gradient {
		gradient[i] = numerator / denominator
	}
	if target != pivot {
		gradient[target] -= 1
	} else if tail != 0 {
		// The pivot probability may round to one before an ordinary subtraction.
		gradient[target] = -tail / denominator
	} else {
		gradient[target] = 0
	}
	return loss, gradient, nil
}
