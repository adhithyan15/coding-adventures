package neuralframework

const (
	lstmMaxSteps = 16
	lstmMaxWidth = 8
	lstmLimit    = 2
)

// LSTMGate contains scalar feature weights, a source-major recurrent grid,
// and biases in destination order. Recurrent[i*H+j] connects i to j.
type LSTMGate struct {
	Input     []float64
	Recurrent []float64
	Bias      []float64
}

// LSTMParameters holds the four NN11 projections. Input writes the
// candidate, Forget retains the old cell, and Read exposes tanh(cell).
type LSTMParameters struct {
	Input     LSTMGate
	Forget    LSTMGate
	Candidate LSTMGate
	Read      LSTMGate
}

// LSTMTrace contains two independent chronological grids, each with a row
// per timestep. Cells are raw persistent values, Hidden is their readout.
type LSTMTrace struct {
	Cells  Grid
	Hidden Grid
}

// LSTMGradient reports terminal hidden-state half squared loss and all
// projection adjoints in the corresponding parameter layout.
type LSTMGradient struct {
	Loss       float64
	Parameters LSTMParameters
}

// LSTM is an immutable fixed-length, scalar-input recurrent model. Each
// inference starts with zero cell and hidden vectors.
type LSTM struct {
	steps  int
	width  int
	params LSTMParameters
}

// NewLSTM validates every dimension and coefficient before copying the four
// gates. The input gate's feature vector sets the hidden width.
func NewLSTM(steps int, params LSTMParameters) (*LSTM, error) {
	width := len(params.Input.Input)
	if steps < 1 || steps > lstmMaxSteps || width < 1 || width > lstmMaxWidth {
		return nil, ErrInvalid
	}
	for _, gate := range lstmGates(params) {
		if !validLSTMVector(gate.Input, width) ||
			!validLSTMVector(gate.Recurrent, width*width) ||
			!validLSTMVector(gate.Bias, width) {
			return nil, ErrInvalid
		}
	}
	return &LSTM{steps: steps, width: width, params: cloneLSTMParameters(params)}, nil
}

func lstmGates(p LSTMParameters) [4]LSTMGate {
	return [4]LSTMGate{p.Input, p.Forget, p.Candidate, p.Read}
}

func validLSTMValue(value float64) bool {
	return finite(value) && value >= -lstmLimit && value <= lstmLimit
}

func validLSTMVector(data []float64, size int) bool {
	if len(data) != size {
		return false
	}
	for _, value := range data {
		if !validLSTMValue(value) {
			return false
		}
	}
	return true
}

func cloneLSTMParameters(p LSTMParameters) LSTMParameters {
	clone := func(g LSTMGate) LSTMGate {
		return LSTMGate{
			Input:     append([]float64(nil), g.Input...),
			Recurrent: append([]float64(nil), g.Recurrent...),
			Bias:      append([]float64(nil), g.Bias...),
		}
	}
	return LSTMParameters{
		Input: clone(p.Input), Forget: clone(p.Forget),
		Candidate: clone(p.Candidate), Read: clone(p.Read),
	}
}

// Parameters returns detached copies of every trained coefficient.
func (m *LSTM) Parameters() LSTMParameters {
	if m == nil || m.width == 0 {
		return LSTMParameters{}
	}
	return cloneLSTMParameters(m.params)
}

type lstmState [lstmMaxWidth]float64

type lstmFrame struct {
	write     lstmState
	forget    lstmState
	candidate lstmState
	read      lstmState
	cell      lstmState
	hidden    lstmState
}

func lstmAffine(g LSTMGate, x float64, state lstmState, dst, width int) float64 {
	var recurrent float64
	for src := 0; src < width; src++ {
		recurrent += state[src] * g.Recurrent[src*width+dst]
	}
	return x*g.Input[dst] + recurrent + g.Bias[dst]
}

func (m *LSTM) forwardLSTM(sequence []float64) [lstmMaxSteps]lstmFrame {
	var tape [lstmMaxSteps]lstmFrame
	var cell, hidden lstmState
	for t, x := range sequence {
		frame := &tape[t]
		for j := 0; j < m.width; j++ {
			frame.write[j] = activate(lstmAffine(m.params.Input, x, hidden, j, m.width), Sigmoid)
			frame.forget[j] = activate(lstmAffine(m.params.Forget, x, hidden, j, m.width), Sigmoid)
			frame.candidate[j] = activate(lstmAffine(m.params.Candidate, x, hidden, j, m.width), Tanh)
			frame.read[j] = activate(lstmAffine(m.params.Read, x, hidden, j, m.width), Sigmoid)
			frame.cell[j] = frame.forget[j]*cell[j] + frame.write[j]*frame.candidate[j]
			frame.hidden[j] = frame.read[j] * activate(frame.cell[j], Tanh)
		}
		cell, hidden = frame.cell, frame.hidden
	}
	return tape
}

// Predict returns raw cell and exposed hidden vectors for every timestep.
func (m *LSTM) Predict(sequence []float64) (LSTMTrace, error) {
	if m == nil || m.width == 0 || !validLSTMVector(sequence, m.steps) {
		return LSTMTrace{}, ErrInvalid
	}
	tape := m.forwardLSTM(sequence)
	cells, hidden := zeros(m.steps, m.width), zeros(m.steps, m.width)
	for t := range cells {
		copy(cells[t], tape[t].cell[:m.width])
		copy(hidden[t], tape[t].hidden[:m.width])
	}
	return LSTMTrace{Cells: cells, Hidden: hidden}, nil
}

// Each projection contributes to shared parameter adjoints and sends its
// preactivation adjoints back to the previous hidden vector through Uᵀ.
func lstmAffineBackward(gate, grad LSTMGate, x float64, previous, upstream lstmState, carry *lstmState, width int) {
	for dst := 0; dst < width; dst++ {
		delta := upstream[dst]
		grad.Input[dst] += x * delta
		grad.Bias[dst] += delta
		for src := 0; src < width; src++ {
			at := src*width + dst
			grad.Recurrent[at] += previous[src] * delta
			carry[src] += gate.Recurrent[at] * delta
		}
	}
}

// Gradients seeds the final exposed hidden state with the target residual.
// The reverse sweep tracks the cell and hidden adjoints independently.
func (m *LSTM) Gradients(sequence, target []float64) (LSTMGradient, error) {
	if m == nil || m.width == 0 || !validLSTMVector(sequence, m.steps) ||
		!validLSTMVector(target, m.width) {
		return LSTMGradient{}, ErrInvalid
	}
	width := m.width
	tape := m.forwardLSTM(sequence)
	var hiddenAdjoint, cellAdjoint lstmState
	var loss float64
	for j, expected := range target {
		hiddenAdjoint[j] = tape[m.steps-1].hidden[j] - expected
		loss += .5 * hiddenAdjoint[j] * hiddenAdjoint[j]
	}
	zeroGate := func() LSTMGate {
		return LSTMGate{Input: make([]float64, width), Recurrent: make([]float64, width*width), Bias: make([]float64, width)}
	}
	grad := LSTMParameters{Input: zeroGate(), Forget: zeroGate(), Candidate: zeroGate(), Read: zeroGate()}
	for t := m.steps - 1; t >= 0; t-- {
		frame := &tape[t]
		var previousCell, previousHidden lstmState
		if t > 0 {
			previousCell, previousHidden = tape[t-1].cell, tape[t-1].hidden
		}
		var write, forget, candidate, read lstmState
		for j := 0; j < width; j++ {
			squashed := activate(frame.cell[j], Tanh)
			// Hidden reads the squashed cell. Add that contribution to
			// the direct memory adjoint before following retention.
			dCell := cellAdjoint[j] + hiddenAdjoint[j]*frame.read[j]*(1-squashed*squashed)
			read[j] = hiddenAdjoint[j] * squashed * frame.read[j] * (1 - frame.read[j])
			forget[j] = dCell * previousCell[j] * frame.forget[j] * (1 - frame.forget[j])
			write[j] = dCell * frame.candidate[j] * frame.write[j] * (1 - frame.write[j])
			candidate[j] = dCell * frame.write[j] * (1 - frame.candidate[j]*frame.candidate[j])
			cellAdjoint[j] = dCell * frame.forget[j]
		}
		hiddenAdjoint = lstmState{}
		x := sequence[t]
		lstmAffineBackward(m.params.Input, grad.Input, x, previousHidden, write, &hiddenAdjoint, width)
		lstmAffineBackward(m.params.Forget, grad.Forget, x, previousHidden, forget, &hiddenAdjoint, width)
		lstmAffineBackward(m.params.Candidate, grad.Candidate, x, previousHidden, candidate, &hiddenAdjoint, width)
		lstmAffineBackward(m.params.Read, grad.Read, x, previousHidden, read, &hiddenAdjoint, width)
	}
	return LSTMGradient{Loss: loss, Parameters: grad}, nil
}

// SGD returns a separate immutable model and the pre-update adjoints.
// Every staged coefficient must remain in the model's admitted domain.
func (m *LSTM) SGD(sequence, target []float64, rate float64) (*LSTM, LSTMGradient, error) {
	if !finite(rate) || rate <= 0 {
		return nil, LSTMGradient{}, ErrInvalid
	}
	g, err := m.Gradients(sequence, target)
	if err != nil {
		return nil, LSTMGradient{}, err
	}
	params := m.Parameters()
	adjoints := lstmGates(g.Parameters)
	for i, gate := range lstmGates(params) {
		adj := adjoints[i]
		blocks := [3][]float64{gate.Input, gate.Recurrent, gate.Bias}
		gradient := [3][]float64{adj.Input, adj.Recurrent, adj.Bias}
		for j, block := range blocks {
			for k, value := range block {
				next := value - rate*gradient[j][k]
				if !validLSTMValue(next) {
					return nil, LSTMGradient{}, ErrInvalid
				}
				block[k] = next
			}
		}
	}
	return &LSTM{steps: m.steps, width: m.width, params: params}, g, nil
}
