package neuralframework

import (
	"errors"
	"math"
)

const (
	maxAttentionLogitAxis = 256
	maxAttentionLogitWork = 1 << 20
)

// ErrScaledDotProductLogits identifies an unsupported score-grid shape,
// work budget, or nonfinite arithmetic.
var ErrScaledDotProductLogits = errors.New("scaled attention logits require bounded rectangular grids and finite arithmetic")

// ScaledDotProductLogitGradients owns the separate derivatives of the query
// rows and the key rows.
type ScaledDotProductLogitGradients struct {
	Query Grid
	Key   Grid
}

func attentionLogitDepth(query, key Grid) int {
	if len(query) == 0 || len(key) == 0 || len(query) > maxAttentionLogitAxis || len(key) > maxAttentionLogitAxis {
		return 0
	}
	depth := len(query[0])
	// Test the triple product by division so shape admission never multiplies
	// caller-supplied dimensions before checking the work budget.
	if depth == 0 || depth > maxAttentionLogitAxis || len(key[0]) != depth ||
		len(query) > maxAttentionLogitWork/len(key)/depth || !validGrid(query) || !validGrid(key) {
		return 0
	}
	return depth
}

func accumulateAttentionLogit(total, left, right float64) (float64, bool) {
	// Round the product before addition, including on CPUs that can fuse it.
	product := float64(left * right)
	updated := float64(total + product)
	return updated, finite(product) && finite(updated)
}

// ScaledDotProductLogits returns query-by-key scores for one attention head.
// Query and key rows have the same feature dimension and can differ in count.
// Every dot product is divided by the square root of the feature dimension.
func ScaledDotProductLogits(query, key Grid) (Grid, error) {
	depth := attentionLogitDepth(query, key)
	if depth == 0 {
		return nil, ErrScaledDotProductLogits
	}
	denominator := math.Sqrt(float64(depth))
	logits := zeros(len(query), len(key))
	for i, queryRow := range query {
		for j, keyRow := range key {
			total := 0.0
			for feature, value := range queryRow {
				var ok bool
				total, ok = accumulateAttentionLogit(total, value, keyRow[feature])
				if !ok {
					return nil, ErrScaledDotProductLogits
				}
			}
			logits[i][j] = float64(total / denominator)
		}
	}
	return logits, nil
}

// ScaledDotProductLogitsBackward applies one upstream derivative per score.
// A query row receives one contribution from each key, and a key row receives
// one contribution from each query. A failure returns an empty result.
func ScaledDotProductLogitsBackward(query, key, upstream Grid) (ScaledDotProductLogitGradients, error) {
	depth := attentionLogitDepth(query, key)
	if depth == 0 || len(upstream) != len(query) || len(upstream[0]) != len(key) || !validGrid(upstream) {
		return ScaledDotProductLogitGradients{}, ErrScaledDotProductLogits
	}
	denominator := math.Sqrt(float64(depth))
	gradient := ScaledDotProductLogitGradients{Query: zeros(len(query), depth), Key: zeros(len(key), depth)}
	for i, queryRow := range query {
		for j, keyRow := range key {
			derivative := float64(upstream[i][j] / denominator)
			for feature, value := range queryRow {
				dq, queryOK := accumulateAttentionLogit(gradient.Query[i][feature], derivative, keyRow[feature])
				dk, keyOK := accumulateAttentionLogit(gradient.Key[j][feature], derivative, value)
				if !queryOK || !keyOK {
					return ScaledDotProductLogitGradients{}, ErrScaledDotProductLogits
				}
				gradient.Query[i][feature], gradient.Key[j][feature] = dq, dk
			}
		}
	}
	return gradient, nil
}
