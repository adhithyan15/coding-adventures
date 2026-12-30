package neuralframework

import "errors"

const (
	maxVectorElmanLength = 64
	maxVectorElmanWidth  = 16
)

// ErrVectorElman identifies an invalid model, example, update, or
// nonfinite intermediate in a vector Elman calculation.
var ErrVectorElman = errors.New("vector Elman requires bounded shapes and finite arithmetic")

// VectorElmanParameters holds the parameters shared by every time step.
// A recurrent row belongs to one source state and indexes all destinations.
type VectorElmanParameters struct {
	InputWeights     []float64
	RecurrentWeights Grid
	Biases           []float64
}

// VectorElmanGradients owns a pre-update prediction, loss, and the derivatives
// of the parameters, each input sample, and the supplied initial state.
type VectorElmanGradients struct {
	Prediction           []float64
	Loss                 float64
	ParameterGradients   VectorElmanParameters
	InputGradients       []float64
	InitialStateGradient []float64
}

// VectorElman is an immutable tanh sequence encoder and SGD snapshot. A
// successful TrainStep returns a new snapshot. The zero value is invalid.
type VectorElman struct {
	length     int
	step       uint64
	parameters VectorElmanParameters
}

func validVectorElmanDimensions(length, width int) bool {
	return length > 0 && length <= maxVectorElmanLength && width > 0 && width <= maxVectorElmanWidth
}

func finiteElmanRow(row []float64) bool {
	for _, value := range row {
		if !finite(value) {
			return false
		}
	}
	return true
}

// NewVectorElman validates the full shape and takes owned parameter copies.
func NewVectorElman(sequenceLength int, parameters VectorElmanParameters) (*VectorElman, error) {
	width := len(parameters.Biases)
	if !validVectorElmanDimensions(sequenceLength, width) ||
		len(parameters.InputWeights) != width || len(parameters.RecurrentWeights) != width {
		return nil, ErrVectorElman
	}
	for _, row := range parameters.RecurrentWeights {
		if len(row) != width {
			return nil, ErrVectorElman
		}
	}
	if !finiteElmanRow(parameters.Biases) || !finiteElmanRow(parameters.InputWeights) || !validGrid(parameters.RecurrentWeights) {
		return nil, ErrVectorElman
	}
	model := VectorElman{length: sequenceLength, parameters: parameters}
	model.parameters = model.Parameters()
	return &model, nil
}

// Parameters returns a detached copy of every parameter.
func (model *VectorElman) Parameters() VectorElmanParameters {
	return VectorElmanParameters{
		InputWeights:     append([]float64(nil), model.parameters.InputWeights...),
		RecurrentWeights: copyGrid(model.parameters.RecurrentWeights),
		Biases:           append([]float64(nil), model.parameters.Biases...),
	}
}

// Step returns the number of committed SGD updates in this snapshot.
func (model *VectorElman) Step() uint64 { return model.step }

func (model *VectorElman) validExampleShape(inputs, initial []float64) bool {
	return model != nil && model.length != 0 &&
		len(inputs) == model.length && len(initial) == len(model.parameters.Biases)
}

func elmanAccumulate(sum, left, right float64) (float64, bool) {
	product := float64(left * right)
	if !finite(product) {
		return 0, false
	}
	result := float64(sum + product)
	return result, finite(result)
}

// Each complete state is saved before the next step uses it. In-place updates
// would mix old and new coordinates and define a different recurrence.
func (model *VectorElman) forwardElman(inputs, initial []float64) (Grid, error) {
	if !finiteElmanRow(inputs) || !finiteElmanRow(initial) {
		return nil, ErrVectorElman
	}
	p := model.parameters
	tape := zeros(model.length+1, len(p.Biases))
	copy(tape[0], initial)
	for t, sample := range inputs {
		for j, bias := range p.Biases {
			var feedback float64
			for i, prior := range tape[t] {
				var ok bool
				feedback, ok = elmanAccumulate(feedback, prior, p.RecurrentWeights[i][j])
				if !ok {
					return nil, ErrVectorElman
				}
			}
			combined, ok := elmanAccumulate(feedback, p.InputWeights[j], sample)
			if !ok {
				return nil, ErrVectorElman
			}
			raw := float64(combined + bias)
			if !finite(raw) {
				return nil, ErrVectorElman
			}
			tape[t+1][j] = activate(raw, Tanh)
		}
	}
	return tape, nil
}

// Predict encodes one sequence from its explicit initial state.
func (model *VectorElman) Predict(inputs, initial []float64) ([]float64, error) {
	if !model.validExampleShape(inputs, initial) {
		return nil, ErrVectorElman
	}
	tape, err := model.forwardElman(inputs, initial)
	if err != nil {
		return nil, err
	}
	return tape[model.length], nil
}

// Gradients differentiates the final half-squared error through every use of
// the shared cell. The returned report does not alias model or caller data.
func (model *VectorElman) Gradients(inputs, initial, target []float64) (VectorElmanGradients, error) {
	if !model.validExampleShape(inputs, initial) || len(target) != len(initial) || !finiteElmanRow(target) {
		return VectorElmanGradients{}, ErrVectorElman
	}
	tape, err := model.forwardElman(inputs, initial)
	if err != nil {
		return VectorElmanGradients{}, err
	}
	prediction := tape[model.length]
	width := len(prediction)
	upstream := make([]float64, width)
	var squaredError float64
	for j, value := range prediction {
		diff := float64(value - target[j])
		var ok bool
		squaredError, ok = elmanAccumulate(squaredError, diff, diff)
		if !ok {
			return VectorElmanGradients{}, ErrVectorElman
		}
		upstream[j] = diff
	}

	p := model.parameters
	shared := VectorElmanParameters{make([]float64, width), zeros(width, width), make([]float64, width)}
	inputsGradient := make([]float64, model.length)
	delta := make([]float64, width)
	// Read every current cotangent before reusing upstream for the previous
	// state. Shared parameters accumulate in this same reverse time order.
	for t := model.length - 1; t >= 0; t-- {
		for j, value := range tape[t+1] {
			square := float64(value * value)
			delta[j] = float64(upstream[j] * float64(1-square))
			if !finite(delta[j]) {
				return VectorElmanGradients{}, ErrVectorElman
			}
		}
		for j, local := range delta {
			var ok bool
			shared.InputWeights[j], ok = elmanAccumulate(shared.InputWeights[j], inputs[t], local)
			if !ok {
				return VectorElmanGradients{}, ErrVectorElman
			}
			shared.Biases[j] = float64(shared.Biases[j] + local)
			if !finite(shared.Biases[j]) {
				return VectorElmanGradients{}, ErrVectorElman
			}
			inputsGradient[t], ok = elmanAccumulate(inputsGradient[t], p.InputWeights[j], local)
			if !ok {
				return VectorElmanGradients{}, ErrVectorElman
			}
		}
		for i, prior := range tape[t] {
			var carry float64
			for j, local := range delta {
				var ok bool
				shared.RecurrentWeights[i][j], ok = elmanAccumulate(shared.RecurrentWeights[i][j], prior, local)
				if !ok {
					return VectorElmanGradients{}, ErrVectorElman
				}
				carry, ok = elmanAccumulate(carry, p.RecurrentWeights[i][j], local)
				if !ok {
					return VectorElmanGradients{}, ErrVectorElman
				}
			}
			upstream[i] = carry
		}
	}
	return VectorElmanGradients{
		Prediction: prediction, Loss: float64(0.5 * squaredError),
		ParameterGradients: shared, InputGradients: inputsGradient, InitialStateGradient: upstream,
	}, nil
}

func updateVectorElmanRow(values, gradients []float64, rate float64) bool {
	for i, gradient := range gradients {
		product := float64(rate * gradient)
		if !finite(product) {
			return false
		}
		values[i] = float64(values[i] - product)
		if !finite(values[i]) {
			return false
		}
	}
	return true
}

// TrainStep applies one checked SGD update. It validates the candidate loss and
// gradients on the same example before returning the new snapshot.
func (model *VectorElman) TrainStep(inputs, initial, target []float64, rate float64) (*VectorElman, VectorElmanGradients, error) {
	if model == nil || model.step >= MaxStep || !finite(rate) || rate <= 0 {
		return nil, VectorElmanGradients{}, ErrVectorElman
	}
	report, err := model.Gradients(inputs, initial, target)
	if err != nil {
		return nil, VectorElmanGradients{}, err
	}
	p, g := model.Parameters(), report.ParameterGradients
	if !updateVectorElmanRow(p.InputWeights, g.InputWeights, rate) ||
		!updateVectorElmanRow(p.Biases, g.Biases, rate) {
		return nil, VectorElmanGradients{}, ErrVectorElman
	}
	for i, row := range p.RecurrentWeights {
		if !updateVectorElmanRow(row, g.RecurrentWeights[i], rate) {
			return nil, VectorElmanGradients{}, ErrVectorElman
		}
	}
	candidate := &VectorElman{length: model.length, step: model.step + 1, parameters: p}
	if _, err := candidate.Gradients(inputs, initial, target); err != nil {
		return nil, VectorElmanGradients{}, err
	}
	return candidate, report, nil
}
