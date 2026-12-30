package neuralframework

import "errors"

const (
	maxFeedForwardRowWidth = 256
	maxFeedForwardRowWork  = 1 << 16
)

// ErrFeedForwardRow identifies an invalid block, shape, saved result, or
// nonfinite quantity in a position-wise feed-forward row.
var ErrFeedForwardRow = errors.New("feed-forward row requires a bounded ReLU-linear block and finite arithmetic")

// FeedForwardRow owns the parameters shared by individual positions.
// A block is immutable after construction.
type FeedForwardRow struct {
	layers []Layer
}

// FeedForwardRowResult holds one position's saved forward rows and the block
// that produced them. A zero value cannot drive backward.
type FeedForwardRowResult struct {
	owner                 *FeedForwardRow
	input, hidden, output []float64
}

// Output returns a detached copy of the output row.
func (result FeedForwardRowResult) Output() []float64 {
	return append([]float64(nil), result.output...)
}

// FeedForwardRowGradients owns the input derivative and both layer gradients.
// The weight and bias arrays use forward layer order.
type FeedForwardRowGradients struct {
	Input           []float64
	WeightGradients [2]Grid
	BiasGradients   [2][]float64
}

// NewFeedForwardRow creates an immutable ReLU-linear block from two dense
// layers. It validates the compute budget before copying any parameters.
func NewFeedForwardRow(first, second Layer) (*FeedForwardRow, error) {
	input, hidden, output := len(first.Weights), len(first.Biases), len(second.Biases)
	if first.Activation != ReLU || second.Activation != Linear ||
		input == 0 || input > maxFeedForwardRowWidth || hidden == 0 || hidden > maxFeedForwardRowWidth ||
		output == 0 || output > maxFeedForwardRowWidth || input+output > maxFeedForwardRowWork/hidden ||
		len(second.Weights) != hidden || len(first.Weights[0]) != hidden || len(second.Weights[0]) != output {
		return nil, ErrFeedForwardRow
	}
	// The existing dense constructor handles ragged rows, finite parameters,
	// and ownership after both layer shapes have passed the stricter budget.
	checked, err := New([]Layer{first, second})
	if err != nil {
		return nil, ErrFeedForwardRow
	}
	return &FeedForwardRow{layers: checked.layers}, nil
}

func validFeedForwardInput(values []float64, width int) bool {
	if len(values) != width {
		return false
	}
	for _, value := range values {
		if !finite(value) {
			return false
		}
	}
	return true
}

func accumulateFeedForwardRow(total, left, right float64) (float64, bool) {
	// Keep product rounding separate even on targets supporting FMA.
	product := float64(left * right)
	updated := float64(total + product)
	return updated, finite(product) && finite(updated)
}

func feedForwardAffine(input []float64, layer Layer) ([]float64, error) {
	result := make([]float64, len(layer.Biases))
	for column, bias := range layer.Biases {
		total := 0.0
		for i, value := range input {
			var ok bool
			total, ok = accumulateFeedForwardRow(total, value, layer.Weights[i][column])
			if !ok {
				return nil, ErrFeedForwardRow
			}
		}
		preactivation := float64(total + bias)
		if !finite(preactivation) {
			return nil, ErrFeedForwardRow
		}
		result[column] = activate(preactivation, layer.Activation)
	}
	return result, nil
}

// Forward computes and saves one input row independently of other positions.
func (block *FeedForwardRow) Forward(input []float64) (FeedForwardRowResult, error) {
	if block == nil || len(block.layers) != 2 || !validFeedForwardInput(input, len(block.layers[0].Weights)) {
		return FeedForwardRowResult{}, ErrFeedForwardRow
	}
	hidden, err := feedForwardAffine(input, block.layers[0])
	if err != nil {
		return FeedForwardRowResult{}, err
	}
	output, err := feedForwardAffine(hidden, block.layers[1])
	if err != nil {
		return FeedForwardRowResult{}, err
	}
	return FeedForwardRowResult{owner: block, input: append([]float64(nil), input...), hidden: hidden, output: output}, nil
}

// Backward applies a context-independent upstream derivative to an owned row
// from this block. An inactive ReLU returns positive-zero local gradients.
func (block *FeedForwardRow) Backward(result FeedForwardRowResult, upstream []float64) (FeedForwardRowGradients, error) {
	if block == nil || result.owner != block || !validFeedForwardInput(upstream, len(result.output)) {
		return FeedForwardRowGradients{}, ErrFeedForwardRow
	}
	first, second := block.layers[0], block.layers[1]
	dSecond := zeros(len(result.hidden), len(upstream))
	dHidden := make([]float64, len(result.hidden))
	for j, activation := range result.hidden {
		if activation <= 0 {
			continue
		}
		for k, adjoint := range upstream {
			dWeight := float64(activation * adjoint)
			hidden, ok := accumulateFeedForwardRow(dHidden[j], second.Weights[j][k], adjoint)
			if !finite(dWeight) || !ok {
				return FeedForwardRowGradients{}, ErrFeedForwardRow
			}
			dHidden[j], dSecond[j][k] = hidden, dWeight
		}
	}
	dFirst := zeros(len(result.input), len(result.hidden))
	dInput := make([]float64, len(result.input))
	for i, value := range result.input {
		for j, activation := range result.hidden {
			if activation <= 0 {
				continue
			}
			dWeight := float64(value * dHidden[j])
			input, ok := accumulateFeedForwardRow(dInput[i], first.Weights[i][j], dHidden[j])
			if !finite(dWeight) || !ok {
				return FeedForwardRowGradients{}, ErrFeedForwardRow
			}
			dInput[i], dFirst[i][j] = input, dWeight
		}
	}
	return FeedForwardRowGradients{
		Input:           dInput,
		WeightGradients: [2]Grid{dFirst, dSecond},
		BiasGradients:   [2][]float64{dHidden, append([]float64(nil), upstream...)},
	}, nil
}
