package neuralframework_test

import (
	"bytes"
	"errors"
	"math"
	"math/rand"
	"reflect"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func elmanParameters(width int, next func() float64) nn.VectorElmanParameters {
	p := nn.VectorElmanParameters{InputWeights: make([]float64, width), RecurrentWeights: make(nn.Grid, width), Biases: make([]float64, width)}
	for i := range p.Biases {
		p.InputWeights[i], p.Biases[i] = next(), next()
		p.RecurrentWeights[i] = make([]float64, width)
		for j := range p.RecurrentWeights[i] {
			p.RecurrentWeights[i][j] = next()
		}
	}
	return p
}

func elmanParameterRows(p nn.VectorElmanParameters) [][]float64 {
	return append([][]float64{p.InputWeights, p.Biases}, p.RecurrentWeights...)
}

// The standalone reference starts with the bias, traverses source columns in
// reverse order, and computes loss directly from the final state.
func elmanReference(p nn.VectorElmanParameters, inputs, initial, target []float64) ([]float64, float64) {
	state := append([]float64(nil), initial...)
	for _, x := range inputs {
		next := make([]float64, len(initial))
		for j := range state {
			z := p.Biases[j] + p.InputWeights[j]*x
			for i := len(state) - 1; i >= 0; i-- {
				z += p.RecurrentWeights[i][j] * state[i]
			}
			next[j] = math.Tanh(z)
		}
		state = next
	}
	var loss float64
	for j, expected := range target {
		diff := expected - state[j]
		loss += diff * diff / 2
	}
	return state, loss
}

func elmanMarshal(t testing.TB, model *nn.VectorElman) []byte {
	t.Helper()
	data, err := model.MarshalBinary()
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func requireElmanRefusal(t testing.TB, next *nn.VectorElman, report nn.VectorElmanGradients, err, expected error) {
	t.Helper()
	if next != nil || !reflect.DeepEqual(report, nn.VectorElmanGradients{}) || !errors.Is(err, expected) {
		t.Fatalf("unclean refusal: model %v, report %+v, error %v", next, report, err)
	}
}

func TestVectorElmanIndependentCentralDifferences(t *testing.T) {
	rng := rand.New(rand.NewSource(20853))
	next := func() float64 { return 1.6*rng.Float64() - 0.8 }
	var comparisons int
	var maxDrift float64
	for setting := 0; setting < 128; setting++ {
		length, width := rng.Intn(7)+1, rng.Intn(5)+1
		p := elmanParameters(width, next)
		inputs, initial, target := make([]float64, length), make([]float64, width), make([]float64, width)
		for i := range inputs {
			inputs[i] = next()
		}
		for i := range initial {
			initial[i], target[i] = next(), next()
		}
		model, err := nn.NewVectorElman(length, p)
		if err != nil {
			t.Fatal(err)
		}
		g, err := model.Gradients(inputs, initial, target)
		if err != nil {
			t.Fatal(err)
		}
		prediction, loss := elmanReference(p, inputs, initial, target)
		if math.Abs(g.Loss-loss) > 2e-14 {
			t.Fatalf("loss %v, want %v", g.Loss, loss)
		}
		actual, err := model.Predict(inputs, initial)
		if err != nil || len(actual) != len(prediction) || !reflect.DeepEqual(actual, g.Prediction) {
			t.Fatalf("prediction mismatch: %v, %v, %v", actual, g.Prediction, err)
		}
		for j, expected := range prediction {
			if math.Abs(actual[j]-expected) > 2e-14 {
				t.Fatalf("prediction coordinate %d = %v, want %v", j, actual[j], expected)
			}
		}
		const epsilon = 1e-6
		primalRows := append(elmanParameterRows(p), inputs, initial)
		adjointRows := append(elmanParameterRows(g.ParameterGradients), g.InputGradients, g.InitialStateGradient)
		for i, row := range primalRows {
			for j, value := range row {
				row[j] = value + epsilon
				_, upper := elmanReference(p, inputs, initial, target)
				row[j] = value - epsilon
				_, lower := elmanReference(p, inputs, initial, target)
				row[j] = value
				drift := math.Abs(adjointRows[i][j] - (upper-lower)/(2*epsilon))
				if !(drift <= 1e-7) {
					t.Fatalf("setting %d coordinate [%d,%d] drift %g", setting, i, j, drift)
				}
				maxDrift = math.Max(drift, maxDrift)
				comparisons++
			}
		}
	}
	t.Logf("128 independent settings, %d derivative coordinates, maximum drift %.3g", comparisons, maxDrift)
}

func TestVectorElmanOwnsStateAndAvoidsFusedRounding(t *testing.T) {
	tiny := math.Ldexp(1, -27)
	inputs, initial := []float64{0}, []float64{1, 1 + tiny}
	p := nn.VectorElmanParameters{
		InputWeights: []float64{0, 1}, RecurrentWeights: nn.Grid{{-1, 1}, {1 - tiny, 0}},
		Biases: []float64{0, 0},
	}
	model, err := nn.NewVectorElman(1, p)
	if err != nil {
		t.Fatal(err)
	}
	state, err := model.Predict(inputs, initial)
	if err != nil || math.Float64bits(state[0]) != 0 || state[1] != math.Tanh(1) {
		t.Fatalf("rounded state=%v err=%v", state, err)
	}
	state[1] = 42
	p.RecurrentWeights[0][1], p.InputWeights[1], p.Biases[1] = 42, 42, 42
	parameters := model.Parameters()
	parameters.RecurrentWeights[0][1], parameters.InputWeights[1], parameters.Biases[1] = 43, 43, 43
	other, err := model.Predict([]float64{1}, []float64{0, 0})
	if err != nil || !reflect.DeepEqual(other, []float64{0, math.Tanh(1)}) {
		t.Fatalf("wrong fresh-state prediction %v, %v", other, err)
	}
	target := []float64{0.2, -0.3}
	result, err := model.Gradients(inputs, initial, target)
	if err != nil || result.Prediction[1] != math.Tanh(1) {
		t.Fatalf("owned gradient prediction %v, %v", result.Prediction, err)
	}
	stateBefore := elmanMarshal(t, model)
	next, report, err := model.TrainStep(inputs, initial, target, .05)
	if err != nil || next.Step() != 1 || !reflect.DeepEqual(report, result) {
		t.Fatalf("update %v, %+v, %v", next, report, err)
	}
	want := elmanMarshal(t, next)
	report.Prediction[1], report.InputGradients[0], report.InitialStateGradient[0] = 61, 62, 63
	report.ParameterGradients.InputWeights[0], report.ParameterGradients.RecurrentWeights[0][0], report.ParameterGradients.Biases[0] = 64, 65, 66
	if !bytes.Equal(want, elmanMarshal(t, next)) || !bytes.Equal(stateBefore, elmanMarshal(t, model)) {
		t.Fatal("gradients changed prior or newly fitted snapshot")
	}
}

func TestVectorElmanBoundsAndRejections(t *testing.T) {
	zero := func() float64 { return 0 }
	max, err := nn.NewVectorElman(64, elmanParameters(16, zero))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := max.Gradients(make([]float64, 64), make([]float64, 16), make([]float64, 16)); err != nil {
		t.Fatal(err)
	}
	for _, shape := range [][2]int{{0, 1}, {65, 1}, {1, 0}, {1, 17}} {
		model, err := nn.NewVectorElman(shape[0], elmanParameters(shape[1], zero))
		if model != nil || !errors.Is(err, nn.ErrVectorElman) {
			t.Fatalf("invalid shape %v: %v", shape, err)
		}
	}
	for _, change := range []func(*nn.VectorElmanParameters){
		func(p *nn.VectorElmanParameters) { p.InputWeights = p.InputWeights[:1] },
		func(p *nn.VectorElmanParameters) { p.RecurrentWeights = p.RecurrentWeights[:1] },
		func(p *nn.VectorElmanParameters) { p.RecurrentWeights[1] = p.RecurrentWeights[1][:1] },
		func(p *nn.VectorElmanParameters) { p.Biases[1] = math.NaN() },
		func(p *nn.VectorElmanParameters) { p.InputWeights[1] = math.Inf(1) },
		func(p *nn.VectorElmanParameters) { p.RecurrentWeights[1][1] = math.Inf(-1) },
	} {
		p := elmanParameters(2, zero)
		change(&p)
		model, err := nn.NewVectorElman(2, p)
		if model != nil || !errors.Is(err, nn.ErrVectorElman) {
			t.Fatalf("invalid parameters accepted: %+v", p)
		}
	}
	model, err := nn.NewVectorElman(2, elmanParameters(2, zero))
	if err != nil {
		t.Fatal(err)
	}
	old := elmanMarshal(t, model)
	for _, rate := range []float64{0, -1, math.Inf(1), math.NaN()} {
		next, report, err := model.TrainStep([]float64{1, 2}, []float64{0, 1}, []float64{0, 1}, rate)
		requireElmanRefusal(t, next, report, err, nn.ErrVectorElman)
	}
	for _, input := range []struct{ samples, initial, target []float64 }{
		{[]float64{1}, []float64{0, 1}, []float64{0, 1}},
		{[]float64{1, 2}, []float64{0}, []float64{0, 1}},
		{[]float64{1, math.Inf(1)}, []float64{0, 1}, []float64{0, 1}},
		{[]float64{1, 2}, []float64{0, math.NaN()}, []float64{0, 1}},
		{[]float64{1, 2}, []float64{0, 1}, []float64{0}},
		{[]float64{1, 2}, []float64{0, 1}, []float64{0, math.MaxFloat64}},
		{[]float64{1, 2}, []float64{0, 1}, []float64{0, math.Inf(1)}},
	} {
		next, report, err := model.TrainStep(input.samples, input.initial, input.target, .1)
		requireElmanRefusal(t, next, report, err, nn.ErrVectorElman)
	}
	for _, invalid := range []*nn.VectorElman{nil, {}} {
		if state, err := invalid.Predict(nil, nil); state != nil || !errors.Is(err, nn.ErrVectorElman) {
			t.Fatalf("uninitialized model was accepted: %v, %v", state, err)
		}
		next, report, err := invalid.TrainStep(nil, nil, nil, 1)
		requireElmanRefusal(t, next, report, err, nn.ErrVectorElman)
	}
	if !bytes.Equal(old, elmanMarshal(t, model)) {
		t.Fatal("rejected call changed previous model")
	}
}

func TestVectorElmanChecksCandidateReversePass(t *testing.T) {
	// A tiny bias changes one output by about 1e-8, but before the
	// initial state the same recurrent weights amplify its reverse carry.
	p := elmanParameters(2, func() float64 { return 0 })
	p.RecurrentWeights[0][1], p.RecurrentWeights[1][1] = 1e146, 1e146
	model, err := nn.NewVectorElman(3, p)
	if err != nil {
		t.Fatal(err)
	}
	inputs, initial, target := []float64{0, 0, 0}, []float64{0, 0}, []float64{1, 0}
	old := elmanMarshal(t, model)
	before, err := model.Gradients(inputs, initial, target)
	if err != nil || !reflect.DeepEqual(before.ParameterGradients.Biases, []float64{-1, 0}) {
		t.Fatalf("initial gradient=%+v, %v", before, err)
	}
	p.Biases[0] = 1e-300
	candidate, err := nn.NewVectorElman(3, p)
	if err != nil {
		t.Fatal(err)
	}
	after, err := candidate.Predict(inputs, initial)
	if err != nil || !(after[1] > 0 && after[1] < 1e-7) {
		t.Fatalf("candidate forward should remain finite: %v, %v", after, err)
	}
	fit, report, err := model.TrainStep(inputs, initial, target, 1e-300)
	requireElmanRefusal(t, fit, report, err, nn.ErrVectorElman)
	if !bytes.Equal(old, elmanMarshal(t, model)) {
		t.Fatal("reverse overflow rewrote previously committed parameters")
	}
}

func TestVectorElmanFiniteIntermediateControls(t *testing.T) {
	max := math.MaxFloat64
	for _, test := range []struct {
		name                                     string
		input, initial, inputWeight, recur, bias float64
	}{
		{"sample product", 2, 0, max, 0, 0},
		{"state product", 0, 2, 0, max, 0},
		{"bias sum", 1, 0, max, 0, max},
	} {
		t.Run(test.name, func(t *testing.T) {
			p := nn.VectorElmanParameters{InputWeights: []float64{test.inputWeight}, RecurrentWeights: nn.Grid{{test.recur}}, Biases: []float64{test.bias}}
			model, err := nn.NewVectorElman(1, p)
			if err != nil {
				t.Fatal(err)
			}
			if result, err := model.Predict([]float64{test.input}, []float64{test.initial}); result != nil || !errors.Is(err, nn.ErrVectorElman) {
				t.Fatalf("pre-tanh overflow was accepted: %v, %v", result, err)
			}
		})
	}
	for _, test := range []struct {
		name                                                   string
		input, initial, inputWeight, recur, bias, target, rate float64
	}{
		{"sample gradient", max, 0, 0, 0, 0, 2, 1},
		{"input cotangent", 0, 0, max, 0, 0, 2, 1},
		{"recurrent gradient", 0, max, 0, 0, 0, 2, 1},
		{"initial cotangent", 0, 0, 0, max, 0, 2, 1},
		{"scaled SGD gradient", 0, 0, 0, 0, 0, 2, max},
		{"input SGD value", .5, .5, max, -max, 0, .5, max},
		{"recurrent SGD value", 0, .5, 0, max, -max / 2, .5, max},
	} {
		t.Run(test.name, func(t *testing.T) {
			p := nn.VectorElmanParameters{InputWeights: []float64{test.inputWeight}, RecurrentWeights: nn.Grid{{test.recur}}, Biases: []float64{test.bias}}
			model, err := nn.NewVectorElman(1, p)
			if err != nil {
				t.Fatal(err)
			}
			old := elmanMarshal(t, model)
			inputs, initial := []float64{test.input}, []float64{test.initial}
			if _, err := model.Predict(inputs, initial); err != nil {
				t.Fatal(err)
			}
			replacement, report, err := model.TrainStep(inputs, initial, []float64{test.target}, test.rate)
			requireElmanRefusal(t, replacement, report, err, nn.ErrVectorElman)
			if !bytes.Equal(old, elmanMarshal(t, model)) {
				t.Fatal("finite-arithmetic fault changed prior snapshot")
			}
		})
	}
}
