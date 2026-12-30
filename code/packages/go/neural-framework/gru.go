package neuralframework

const (
	gruMaxSteps = 16
	gruMaxWidth = 8
	gruLimit    = 2
)

// GRUGate holds one scalar input weight and bias per destination. The
// recurrent weight from source i to destination j is Recurrent[i*H+j].
type GRUGate struct {
	Input     []float64
	Recurrent []float64
	Bias      []float64
}

// GRUParameters contains the reset-before, update-as-write GRU gate weights.
type GRUParameters struct {
	Reset     GRUGate
	Update    GRUGate
	Candidate GRUGate
}

// GRUGradient reports final-state half squared loss and all gate adjoints.
// Its arrays belong to the caller.
type GRUGradient struct {
	Loss       float64
	Parameters GRUParameters
}

// GRU is an immutable fixed-length, scalar-input recurrent model. Every
// sequence starts from zero and SGD returns a separate model.
type GRU struct {
	steps  int
	width  int
	params GRUParameters
}

// NewGRU validates the entire model before copying its parameters. Width is
// inferred from Reset.Input and must agree across the three gates.
func NewGRU(steps int, params GRUParameters) (*GRU, error) {
	width := len(params.Reset.Input)
	if steps < 1 || steps > gruMaxSteps || width < 1 || width > gruMaxWidth {
		return nil, ErrInvalid
	}
	for _, gate := range []GRUGate{params.Reset, params.Update, params.Candidate} {
		if !validGRUVector(gate.Input, width) || !validGRUVector(gate.Recurrent, width*width) ||
			!validGRUVector(gate.Bias, width) {
			return nil, ErrInvalid
		}
	}
	return &GRU{steps: steps, width: width, params: cloneGRUParameters(params)}, nil
}

func validGRUValue(v float64) bool {
	return finite(v) && v >= -gruLimit && v <= gruLimit
}

func validGRUVector(xs []float64, length int) bool {
	if len(xs) != length {
		return false
	}
	for _, v := range xs {
		if !validGRUValue(v) {
			return false
		}
	}
	return true
}

func cloneGRUParameters(p GRUParameters) GRUParameters {
	cloneGate := func(g GRUGate) GRUGate {
		return GRUGate{
			Input:     append([]float64(nil), g.Input...),
			Recurrent: append([]float64(nil), g.Recurrent...),
			Bias:      append([]float64(nil), g.Bias...),
		}
	}
	return GRUParameters{Reset: cloneGate(p.Reset), Update: cloneGate(p.Update), Candidate: cloneGate(p.Candidate)}
}

// Parameters returns detached copies of the three gates.
func (m *GRU) Parameters() GRUParameters {
	if m == nil || m.width == 0 {
		return GRUParameters{}
	}
	return cloneGRUParameters(m.params)
}

type gruState [gruMaxWidth]float64

type gruFrame struct {
	previous  gruState
	reset     gruState
	update    gruState
	gated     gruState
	candidate gruState
	state     gruState
}

func gruAffine(g GRUGate, x float64, source gruState, dst, width int) float64 {
	sum := x*g.Input[dst] + g.Bias[dst]
	for src := 0; src < width; src++ {
		sum += source[src] * g.Recurrent[src*width+dst]
	}
	return sum
}

// Store the activated gates and their inputs. Reverse mode needs each of
// them, but neither preactivations nor an unbounded history.
func (m *GRU) forwardGRU(sequence []float64) [gruMaxSteps]gruFrame {
	var tape [gruMaxSteps]gruFrame
	var previous gruState
	for t, x := range sequence {
		f := &tape[t]
		f.previous = previous
		for i := 0; i < m.width; i++ {
			f.reset[i] = activate(gruAffine(m.params.Reset, x, previous, i, m.width), Sigmoid)
			f.update[i] = activate(gruAffine(m.params.Update, x, previous, i, m.width), Sigmoid)
			f.gated[i] = f.reset[i] * previous[i]
		}
		for i := 0; i < m.width; i++ {
			f.candidate[i] = activate(gruAffine(m.params.Candidate, x, f.gated, i, m.width), Tanh)
			f.state[i] = (1-f.update[i])*previous[i] + f.update[i]*f.candidate[i]
		}
		previous = f.state
	}
	return tape
}

// Predict returns one owned hidden-state row per timestep.
func (m *GRU) Predict(sequence []float64) (Grid, error) {
	if m == nil || m.width == 0 || !validGRUVector(sequence, m.steps) {
		return nil, ErrInvalid
	}
	tape := m.forwardGRU(sequence)
	states := zeros(m.steps, m.width)
	for t := range states {
		copy(states[t], tape[t].state[:m.width])
	}
	return states, nil
}

// An affine adjoint accumulates into the shared parameter adjoints, then
// sends one value back to each source through the transpose of its grid.
func gruAffineBackward(gate GRUGate, grad GRUGate, x float64, source, upstream gruState, width int) gruState {
	var carry gruState
	for dst := 0; dst < width; dst++ {
		delta := upstream[dst]
		grad.Input[dst] += x * delta
		grad.Bias[dst] += delta
		for src := 0; src < width; src++ {
			weight := src*width + dst
			grad.Recurrent[weight] += source[src] * delta
			carry[src] += gate.Recurrent[weight] * delta
		}
	}
	return carry
}

// Gradients propagates final-state half squared loss backward through the
// full sequence, accumulating all shared input, recurrent, and bias adjoints.
func (m *GRU) Gradients(sequence, target []float64) (GRUGradient, error) {
	if m == nil || m.width == 0 || !validGRUVector(sequence, m.steps) || !validGRUVector(target, m.width) {
		return GRUGradient{}, ErrInvalid
	}
	width := m.width
	tape := m.forwardGRU(sequence)
	var carry gruState
	var loss float64
	for i, goal := range target {
		carry[i] = tape[m.steps-1].state[i] - goal
		loss += .5 * carry[i] * carry[i]
	}
	zeroGate := func() GRUGate {
		return GRUGate{Input: make([]float64, width), Recurrent: make([]float64, width*width), Bias: make([]float64, width)}
	}
	grad := GRUParameters{Reset: zeroGate(), Update: zeroGate(), Candidate: zeroGate()}
	for t := m.steps - 1; t >= 0; t-- {
		f := &tape[t]
		var candidate, update, reset, previous gruState
		for i := 0; i < width; i++ {
			// The mixture sends a direct contribution to the previous
			// state and sends a separate credit to the new candidate.
			candidate[i] = carry[i] * f.update[i] * (1 - f.candidate[i]*f.candidate[i])
			update[i] = carry[i] * (f.candidate[i] - f.previous[i]) * f.update[i] * (1 - f.update[i])
			previous[i] = carry[i] * (1 - f.update[i])
		}
		gated := gruAffineBackward(m.params.Candidate, grad.Candidate, sequence[t], f.gated, candidate, width)
		for i := 0; i < width; i++ {
			// Differentiate the source gate r*h before its recurrent grid.
			previous[i] += gated[i] * f.reset[i]
			reset[i] = gated[i] * f.previous[i] * f.reset[i] * (1 - f.reset[i])
		}
		fromReset := gruAffineBackward(m.params.Reset, grad.Reset, sequence[t], f.previous, reset, width)
		fromUpdate := gruAffineBackward(m.params.Update, grad.Update, sequence[t], f.previous, update, width)
		for i := 0; i < width; i++ {
			carry[i] = previous[i] + fromReset[i] + fromUpdate[i]
		}
	}
	return GRUGradient{Loss: loss, Parameters: grad}, nil
}

// SGD returns the immutable updated model and the pre-update gradient. A
// rejected update exposes neither partial parameters nor a partial result.
func (m *GRU) SGD(sequence, target []float64, rate float64) (*GRU, GRUGradient, error) {
	if !finite(rate) || rate <= 0 {
		return nil, GRUGradient{}, ErrInvalid
	}
	g, err := m.Gradients(sequence, target)
	if err != nil {
		return nil, GRUGradient{}, err
	}
	p := m.Parameters()
	pairs := [...]struct{ next, adj GRUGate }{
		{p.Reset, g.Parameters.Reset},
		{p.Update, g.Parameters.Update},
		{p.Candidate, g.Parameters.Candidate},
	}
	for _, pair := range pairs {
		for _, block := range [...]struct{ values, gradients []float64 }{
			{pair.next.Input, pair.adj.Input},
			{pair.next.Recurrent, pair.adj.Recurrent},
			{pair.next.Bias, pair.adj.Bias},
		} {
			for i, v := range block.values {
				next := v - rate*block.gradients[i]
				if !validGRUValue(next) {
					return nil, GRUGradient{}, ErrInvalid
				}
				block.values[i] = next
			}
		}
	}
	return &GRU{steps: m.steps, width: m.width, params: p}, g, nil
}
