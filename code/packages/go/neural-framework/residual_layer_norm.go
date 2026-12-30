package neuralframework

import (
	"errors"
	"math"
)

const maxResidualLayerNormWidth = 256

// ErrResidualLayerNorm reports an incompatible row or nonfinite arithmetic.
var ErrResidualLayerNorm = errors.New("invalid residual layer norm row or arithmetic")

// ResidualLayerNormResult owns the data needed by the row adjoint.
type ResidualLayerNormResult struct {
	output      []float64
	normalized  []float64
	gamma       []float64
	denominator float64
}

// Values returns a detached copy of the normalized affine output.
func (result ResidualLayerNormResult) Values() []float64 {
	return append([]float64(nil), result.output...)
}

// ResidualLayerNormGradients contains detached adjoints of the four input rows.
type ResidualLayerNormGradients struct {
	Residual []float64
	Branch   []float64
	Gamma    []float64
	Beta     []float64
}

// ResidualLayerNormRow adds one residual and branch row, then normalizes
// across features with population variance and epsilon inside the square root.
func ResidualLayerNormRow(residual, branch, gamma, beta []float64, epsilon float64) (ResidualLayerNormResult, error) {
	n := len(residual)
	if n == 0 || n > maxResidualLayerNormWidth || len(branch) != n || len(gamma) != n ||
		len(beta) != n || !finite(epsilon) || epsilon <= 0 {
		return ResidualLayerNormResult{}, ErrResidualLayerNorm
	}
	row := make([]float64, n)
	for i := range row {
		if !finite(residual[i]) || !finite(branch[i]) || !finite(gamma[i]) || !finite(beta[i]) {
			return ResidualLayerNormResult{}, ErrResidualLayerNorm
		}
		row[i] = float64(residual[i] + branch[i])
		if !finite(row[i]) {
			return ResidualLayerNormResult{}, ErrResidualLayerNorm
		}
	}

	if n == 1 {
		return ResidualLayerNormResult{
			output: []float64{beta[0]}, normalized: []float64{0}, gamma: []float64{gamma[0]},
			denominator: math.Sqrt(epsilon),
		}, nil
	}

	// Anchor before computing the mean so a large common offset does not
	// absorb the smaller differences during centering.
	anchor := row[0]
	width := float64(n)
	var meanDifference float64
	for i, value := range row {
		row[i] = float64(value - anchor)
		meanDifference += row[i] / width
	}

	var variance float64
	for i, difference := range row {
		row[i] = float64(difference - meanDifference)
		square := float64(row[i] * row[i])
		variance += square / width
	}
	denominator := math.Sqrt(variance + epsilon)
	if !finite(denominator) {
		return ResidualLayerNormResult{}, ErrResidualLayerNorm
	}
	output := make([]float64, n)
	for i, centered := range row {
		row[i] = float64(centered / denominator)
		scaled := float64(row[i] * gamma[i])
		output[i] = float64(scaled + beta[i])
		if !finite(output[i]) {
			return ResidualLayerNormResult{}, ErrResidualLayerNorm
		}
	}
	return ResidualLayerNormResult{output, row, append([]float64(nil), gamma...), denominator}, nil
}

// ResidualLayerNormRowBackward differentiates the sum, population statistics
// and affine map saved by a successful row.
func ResidualLayerNormRowBackward(result ResidualLayerNormResult, upstream []float64) (ResidualLayerNormGradients, error) {
	n := len(result.normalized)
	if n == 0 || len(upstream) != n {
		return ResidualLayerNormGradients{}, ErrResidualLayerNorm
	}
	for _, incoming := range upstream {
		if !finite(incoming) {
			return ResidualLayerNormGradients{}, ErrResidualLayerNorm
		}
	}
	if n == 1 {
		return ResidualLayerNormGradients{
			Residual: []float64{0}, Branch: []float64{0}, Gamma: []float64{0}, Beta: []float64{upstream[0]},
		}, nil
	}

	input := make([]float64, n)
	affine := make([]float64, n)
	width := float64(n)
	var mean, moment float64
	for i, incoming := range upstream {
		input[i] = float64(incoming * result.gamma[i])
		affine[i] = float64(incoming * result.normalized[i])
		if !finite(affine[i]) {
			return ResidualLayerNormGradients{}, ErrResidualLayerNorm
		}
		product := float64(input[i] * result.normalized[i])
		mean += input[i] / width
		moment += product / width
	}
	for i, q := range input {
		projection := float64(result.normalized[i] * moment)
		centered := float64(q - mean)
		input[i] = float64((centered - projection) / result.denominator)
		if !finite(input[i]) {
			return ResidualLayerNormGradients{}, ErrResidualLayerNorm
		}
	}
	return ResidualLayerNormGradients{
		Residual: input, Branch: append([]float64(nil), input...),
		Gamma: affine, Beta: append([]float64(nil), upstream...),
	}, nil
}
