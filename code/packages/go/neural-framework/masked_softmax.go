package neuralframework

import (
	"errors"
	"math"
	"math/big"
)

const (
	maxMaskedSoftmaxRowWidth = 1 << 16
	// Products of three binary64 factors have least quantum 2^-3222. The
	// row limit keeps vector-Jacobian intermediates below 2^1041 in magnitude.
	maskedSoftmaxExactBits = 4608
)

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
	// Factor the pairwise Jacobian into two dyadic reductions. A bounded
	// exact intermediate keeps small terms even when several larger scales
	// cancel. Convert to float64 only after multiplying by the probability.
	var mass, moment, probability, derivative, work big.Float
	for _, number := range []*big.Float{&mass, &moment, &probability, &derivative, &work} {
		number.SetPrec(maskedSoftmaxExactBits)
	}
	for i, value := range p {
		if value > 0 {
			probability.SetFloat64(value)
			derivative.SetFloat64(upstream[i])
			mass.Add(&mass, &probability)
			work.Mul(&probability, &derivative)
			moment.Add(&moment, &work)
		}
	}
	for i, value := range p {
		if value > 0 {
			probability.SetFloat64(value)
			derivative.SetFloat64(upstream[i])
			work.Mul(&derivative, &mass)
			work.Sub(&work, &moment)
			work.Mul(&work, &probability)
			gradient[i], _ = work.Float64()
			if !finite(gradient[i]) {
				return nil, ErrMaskedSoftmaxRow
			}
		}
	}
	return gradient, nil
}
