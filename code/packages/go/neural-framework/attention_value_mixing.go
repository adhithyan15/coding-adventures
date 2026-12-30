package neuralframework

import "errors"

const (
	maxAttentionMixAxis = 256
	maxAttentionMixWork = 1 << 20
)

// ErrMixAttentionValues identifies an invalid grid shape, work budget, or
// nonfinite arithmetic in value mixing.
var ErrMixAttentionValues = errors.New("attention value mixing requires bounded rectangular grids and finite arithmetic")

// AttentionValueGradients owns independent weight and value derivatives.
type AttentionValueGradients struct {
	Weights Grid
	Values  Grid
}

func attentionValueWidth(weights, values Grid) int {
	if len(weights) == 0 || len(values) == 0 || len(weights) > maxAttentionMixAxis || len(values) > maxAttentionMixAxis {
		return 0
	}
	width := len(values[0])
	// Count every query/key/feature contribution before allocating output.
	if width == 0 || width > maxAttentionMixAxis || len(weights[0]) != len(values) ||
		len(weights) > maxAttentionMixWork/len(values)/width || !validGrid(weights) || !validGrid(values) {
		return 0
	}
	return width
}

func accumulateAttentionValue(total, left, right float64) (float64, bool) {
	// Round before adding even on a CPU capable of fusing both operations.
	product := float64(left * right)
	updated := float64(total + product)
	return updated, finite(product) && finite(updated)
}

// MixAttentionValues computes a weighted sum of value rows for each query.
// A zero weight row yields a positive-zero context row.
func MixAttentionValues(weights, values Grid) (Grid, error) {
	width := attentionValueWidth(weights, values)
	if width == 0 {
		return nil, ErrMixAttentionValues
	}
	context := zeros(len(weights), width)
	for i, weightRow := range weights {
		for j, weight := range weightRow {
			for feature, value := range values[j] {
				sum, ok := accumulateAttentionValue(context[i][feature], weight, value)
				if !ok {
					return nil, ErrMixAttentionValues
				}
				context[i][feature] = sum
			}
		}
	}
	return context, nil
}

// MixAttentionValuesBackward applies the adjoint to one upstream derivative
// per context coordinate. Each weight still has a derivative from its value
// row when that weight is zero. A zero weight contributes zero to dValues.
func MixAttentionValuesBackward(weights, values, upstream Grid) (AttentionValueGradients, error) {
	width := attentionValueWidth(weights, values)
	if width == 0 || len(upstream) != len(weights) || len(upstream[0]) != width || !validGrid(upstream) {
		return AttentionValueGradients{}, ErrMixAttentionValues
	}
	gradient := AttentionValueGradients{Weights: zeros(len(weights), len(values)), Values: zeros(len(values), width)}
	for i, weightRow := range weights {
		for j, weight := range weightRow {
			for feature, value := range values[j] {
				derivative := upstream[i][feature]
				dWeight, weightOK := accumulateAttentionValue(gradient.Weights[i][j], derivative, value)
				dValue, valueOK := accumulateAttentionValue(gradient.Values[j][feature], weight, derivative)
				if !weightOK || !valueOK {
					return AttentionValueGradients{}, ErrMixAttentionValues
				}
				gradient.Weights[i][j], gradient.Values[j][feature] = dWeight, dValue
			}
		}
	}
	return gradient, nil
}
