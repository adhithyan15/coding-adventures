package neuralframework

import (
	"errors"
	"math"
)

const maxMaskedSoftmaxRowWidth = 1 << 16

// ErrMaskedSoftmaxRow identifies a bad row shape, forward result, or number.
var ErrMaskedSoftmaxRow = errors.New("masked softmax requires matching bounded rows and finite values")

// MaskedSoftmaxRowResult owns the probabilities needed for one backward pass.
// The zero value does not represent a completed forward pass.
type MaskedSoftmaxRowResult struct {
	probabilities []float64
}

// Probabilities returns a detached copy in column order.
func (result MaskedSoftmaxRowResult) Probabilities() []float64 {
	return append([]float64(nil), result.probabilities...)
}

// MaskedSoftmaxRow normalizes a score row using only columns whose mask is
// true. A fully masked row returns an owned row of positive zeros.
func MaskedSoftmaxRow(scores []float64, allowed []bool) (MaskedSoftmaxRowResult, error) {
	width := len(scores)
	if width == 0 || width > maxMaskedSoftmaxRowWidth || len(allowed) != width {
		return MaskedSoftmaxRowResult{}, ErrMaskedSoftmaxRow
	}
	maximum := math.Inf(-1)
	for i, score := range scores {
		if !finite(score) {
			return MaskedSoftmaxRowResult{}, ErrMaskedSoftmaxRow
		}
		if allowed[i] && score > maximum {
			maximum = score
		}
	}
	p := make([]float64, width)
	if math.IsInf(maximum, -1) {
		return MaskedSoftmaxRowResult{probabilities: p}, nil
	}
	total := 0.0
	for i, score := range scores {
		if allowed[i] {
			// A difference below the finite range contributes exp(-Inf) = 0.
			p[i] = math.Exp(float64(score - maximum))
			total = float64(total + p[i])
		}
	}
	// The winner contributes 1 and no term exceeds 1, so 1 <= total <= width.
	for i, value := range p {
		p[i] = float64(value / total)
	}
	return MaskedSoftmaxRowResult{probabilities: p}, nil
}

// MaskedSoftmaxRowBackward applies the softmax Jacobian to one upstream row.
// It leaves zero-probability columns at positive zero and returns owned data.
func MaskedSoftmaxRowBackward(result MaskedSoftmaxRowResult, upstream []float64) ([]float64, error) {
	p := result.probabilities
	if len(p) == 0 || len(upstream) != len(p) {
		return nil, ErrMaskedSoftmaxRow
	}
	low, high := math.Inf(1), math.Inf(-1)
	for i, value := range upstream {
		if !finite(value) {
			return nil, ErrMaskedSoftmaxRow
		}
		if p[i] > 0 {
			low = math.Min(low, value)
			high = math.Max(high, value)
		}
	}
	gradient := make([]float64, len(p))
	// A fully masked row has no participants. A constant upstream on the
	// participating columns is in the null space of the softmax Jacobian.
	if low >= high {
		return gradient, nil
	}
	scale := 1.0
	if math.Max(math.Abs(low), math.Abs(high)) > math.MaxFloat64/4 {
		scale = 0.25
	}
	// Factor the pairwise Jacobian into probability mass and a weighted
	// moment. Retain their corrections through subtraction, otherwise a
	// representable tail or small term between extreme signs can disappear.
	var mass, moment softmaxSum
	for i, probability := range p {
		if probability > 0 {
			value := float64(upstream[i] * scale)
			weighted := float64(value * probability)
			mass.add(probability)
			moment.add(weighted)
			moment.add(math.FMA(value, probability, -weighted))
		}
	}
	for i, probability := range p {
		if probability > 0 {
			value := float64(upstream[i] * scale)
			product := float64(value * mass.high)
			correction := float64(math.FMA(value, mass.high, -product) + float64(value*mass.low))
			difference := float64(float64(product-moment.high) + float64(correction-moment.low))
			gradient[i] = float64(float64(probability/scale) * difference)
			if !finite(gradient[i]) {
				return nil, ErrMaskedSoftmaxRow
			}
		}
	}
	return gradient, nil
}

// A Neumaier sum retains the part rounded out when the next term changes the
// main accumulator. Keeping that correction separate is essential when the
// main terms later cancel or are subtracted from another reduction.
type softmaxSum struct {
	high, low float64
}

func (sum *softmaxSum) add(value float64) {
	updated := float64(sum.high + value)
	if math.Abs(sum.high) >= math.Abs(value) {
		sum.low += float64(float64(sum.high-updated) + value)
	} else {
		sum.low += float64(float64(value-updated) + sum.high)
	}
	sum.high = updated
}
