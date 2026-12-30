package neuralframework

import (
	"errors"
	"math"
	"math/rand"
	"reflect"
	"sync"
	"testing"
)

func gruFixture() GRUParameters {
	return GRUParameters{
		Reset:     GRUGate{[]float64{.6, -.5}, []float64{.12, -.26, .31, .12}, []float64{-.45, .35}},
		Update:    GRUGate{[]float64{-.6, .45}, []float64{.5, -.35, .48, .25}, []float64{-.7, -.4}},
		Candidate: GRUGate{[]float64{.8, -.65}, []float64{.5, .9, -.82, .5}, []float64{.08, -.14}},
	}
}

func gruParts(p GRUParameters) [][]float64 {
	return [][]float64{
		p.Reset.Input, p.Reset.Recurrent, p.Reset.Bias,
		p.Update.Input, p.Update.Recurrent, p.Update.Bias,
		p.Candidate.Input, p.Candidate.Recurrent, p.Candidate.Bias,
	}
}

// This destination-first reference never calls package recurrence, activation,
// or gradient helpers. The alternatives are causal controls for wrong maps.
func gruReference(p GRUParameters, input []float64, wrongReset, wrongUpdate bool) Grid {
	width := len(p.Reset.Input)
	prev := make([]float64, width)
	pred := make(Grid, len(input))
	logistic := func(v float64) float64 { return 1 / (1 + math.Exp(-v)) }
	for t, sample := range input {
		reset := make([]float64, width)
		update := make([]float64, width)
		weights := func(g GRUGate, dst int, src []float64) float64 {
			sum := g.Bias[dst]
			for i, v := range src {
				sum += g.Recurrent[i*width+dst] * v
			}
			return sum + sample*g.Input[dst]
		}
		for j := range reset {
			reset[j] = logistic(weights(p.Reset, j, prev))
			update[j] = logistic(weights(p.Update, j, prev))
		}
		next := make([]float64, width)
		for j := range next {
			activation := p.Candidate.Bias[j] + sample*p.Candidate.Input[j]
			for i, h := range prev {
				source := i
				if wrongReset {
					source = j
				}
				activation += p.Candidate.Recurrent[i*width+j] * reset[source] * h
			}
			write := update[j]
			if wrongUpdate {
				write = 1 - write
			}
			next[j] = prev[j] + write*(math.Tanh(activation)-prev[j])
		}
		pred[t] = next
		prev = next
	}
	return pred
}

func gruReferenceLoss(p GRUParameters, input, target []float64) float64 {
	rows := gruReference(p, input, false, false)
	var loss float64
	for i, v := range rows[len(rows)-1] {
		d := v - target[i]
		loss += d * d / 2
	}
	return loss
}

func TestGRUForwardAndCausalControls(t *testing.T) {
	p := gruFixture()
	input := []float64{1.1, -.7, .4, .16, -.255, .45}
	net, err := NewGRU(len(input), p)
	if err != nil {
		t.Fatal(err)
	}
	states, err := net.Predict(input)
	if err != nil {
		t.Fatal(err)
	}
	correct := gruReference(p, input, false, false)
	for i := range states {
		for j := range states[i] {
			if math.Abs(correct[i][j]-states[i][j]) > 2e-15 {
				t.Fatalf("state %d/%d differs: got %.17g, expected %.17g", i, j, states[i][j], correct[i][j])
			}
		}
	}
	last := len(states) - 1
	resetAfter := gruReference(p, input, true, false)
	updateRetains := gruReference(p, input, false, true)
	if math.Abs(correct[last][1]-resetAfter[last][1]) < .001 ||
		math.Abs(correct[last][1]-updateRetains[last][1]) < .01 {
		t.Fatal("asymmetric GRU does not distinguish reset/update mutations")
	}
	changed := append([]float64(nil), input...)
	changed[last] = -1.25
	output, err := net.Predict(changed)
	if err != nil || !reflect.DeepEqual(states[:last], output[:last]) ||
		reflect.DeepEqual(states[last], output[last]) {
		t.Fatal("sequence prediction is not causal")
	}
}

func TestGRUGradientsMatchIndependentAllParameterDifferences(t *testing.T) {
	rng := rand.New(rand.NewSource(20853))
	for _, shape := range [][2]int{{1, 1}, {2, 2}, {2, 6}, {3, 9}, {8, 16}} {
		width, steps := shape[0], shape[1]
		makeGate := func() GRUGate {
			return GRUGate{make([]float64, width), make([]float64, width*width), make([]float64, width)}
		}
		p := GRUParameters{makeGate(), makeGate(), makeGate()}
		parameters := gruParts(p)
		input, target := make([]float64, steps), make([]float64, width)
		for _, xs := range append(parameters, input, target) {
			for i := range xs {
				xs[i] = rng.Float64() - .5
			}
		}
		model, err := NewGRU(steps, p)
		if err != nil {
			t.Fatal(err)
		}
		g, err := model.Gradients(input, target)
		if err != nil || math.Abs(g.Loss-gruReferenceLoss(p, input, target)) > 2e-15 {
			t.Fatalf("%v loss %g error %v", shape, g.Loss, err)
		}
		adj := gruParts(g.Parameters)
		for block, params := range parameters {
			for j, value := range params {
				const eps = 2e-6
				params[j] = value + eps
				up := gruReferenceLoss(p, input, target)
				params[j] = value - eps
				down := gruReferenceLoss(p, input, target)
				params[j] = value
				difference := math.Abs(adj[block][j] - (up-down)/(2*eps))
				if difference > 2e-9 {
					t.Fatalf("%v block %d parameter %d derivative differs by %g", shape, block, j, difference)
				}
			}
		}
	}
}

func TestGRUTransactionalSGDAndResultOwnership(t *testing.T) {
	p := gruFixture()
	before := gruFixture()
	input := []float64{1.1, -.7, .4, .16, -.255, .45}
	target := []float64{.4, -.2}
	m, err := NewGRU(len(input), p)
	if err != nil {
		t.Fatal(err)
	}
	p.Reset.Input[0] = 2
	exposed := m.Parameters()
	exposed.Candidate.Recurrent[0] = -2
	if !reflect.DeepEqual(before, m.Parameters()) {
		t.Fatal("model parameters alias user slices")
	}
	states, err := m.Predict(input)
	if err != nil {
		t.Fatal(err)
	}
	initial, err := m.Gradients(input, target)
	if err != nil {
		t.Fatal(err)
	}
	next, rejected, err := m.SGD(input, target, math.MaxFloat64)
	if !errors.Is(err, ErrInvalid) || next != nil || !reflect.DeepEqual(rejected, GRUGradient{}) ||
		!reflect.DeepEqual(before, m.Parameters()) {
		t.Fatal("failed SGD changed state or returned a partial result")
	}
	const rate = .07
	next, g, err := m.SGD(input, target, rate)
	if err != nil || !reflect.DeepEqual(initial, g) {
		t.Fatalf("retry gradients differ: %v", err)
	}
	a, b, c := gruParts(before), gruParts(next.Parameters()), gruParts(g.Parameters)
	for i := range a {
		for j, x := range a[i] {
			if got, want := b[i][j], x-rate*c[i][j]; math.Float64bits(got) != math.Float64bits(want) {
				t.Fatalf("changed update order at %d/%d: %g != %g", i, j, got, want)
			}
		}
	}
	updated, err := next.Gradients(input, target)
	if err != nil || updated.Loss >= g.Loss {
		t.Fatalf("valid SGD did not improve this sample: %v", err)
	}
	g.Parameters.Candidate.Bias[0] = math.NaN()
	states[0][0] = math.NaN()
	again, err := m.Predict(input)
	if err != nil || math.IsNaN(again[0][0]) || !reflect.DeepEqual(before, m.Parameters()) {
		t.Fatal("detached result mutation changed model")
	}
}

func TestGRURejectsLateUpdateAndPreservesSignedZero(t *testing.T) {
	zero := math.Copysign(0, -1)
	p := GRUParameters{
		Reset:     GRUGate{[]float64{zero}, []float64{zero}, []float64{zero}},
		Update:    GRUGate{[]float64{0}, []float64{0}, []float64{0}},
		Candidate: GRUGate{[]float64{0}, []float64{0}, []float64{1.9}},
	}
	m, err := NewGRU(1, p)
	if err != nil {
		t.Fatal(err)
	}
	input, target := []float64{.1}, []float64{2}
	g, err := m.Gradients(input, target)
	if err != nil {
		t.Fatal(err)
	}
	// Only the final candidate bias leaves the domain. Earlier updates
	// include a real change to the update bias and candidate input weight.
	const rate = 4
	if v := -rate * g.Parameters.Update.Bias[0]; v <= 0 || v > 2 {
		t.Fatalf("control must change an earlier parameter within the domain: %g", v)
	}
	if v := 1.9 - rate*g.Parameters.Candidate.Bias[0]; v <= 2 {
		t.Fatalf("control must reject final candidate bias: %g", v)
	}
	if next, _, err := m.SGD(input, target, rate); next != nil || !errors.Is(err, ErrInvalid) {
		t.Fatal("accepted partially staged update")
	}
	parameters := m.Parameters()
	if !reflect.DeepEqual(parameters, p) || !math.Signbit(parameters.Reset.Input[0]) {
		t.Fatal("late update failure changed the receiver")
	}
	if next, _, err := m.SGD(input, target, .05); next == nil || err != nil {
		t.Fatalf("valid update retry failed: %v", err)
	}
}

func TestGRUBoundedValuesAndMalformedShapes(t *testing.T) {
	for _, steps := range []int{-1, 0, 17, math.MaxInt} {
		if m, err := NewGRU(steps, gruFixture()); m != nil || !errors.Is(err, ErrInvalid) {
			t.Fatalf("accepted steps %d", steps)
		}
	}
	for _, mutate := range []func(*GRUParameters){
		func(p *GRUParameters) { p.Reset.Input = nil },
		func(p *GRUParameters) { p.Reset.Input = make([]float64, 9) },
		func(p *GRUParameters) { p.Reset.Recurrent = p.Reset.Recurrent[:3] },
		func(p *GRUParameters) { p.Update.Input[0] = math.Nextafter(2, 3) },
		func(p *GRUParameters) { p.Update.Bias = []float64{1} },
		func(p *GRUParameters) { p.Candidate.Recurrent[0] = math.Inf(-1) },
		func(p *GRUParameters) { p.Candidate.Bias[0] = math.NaN() },
	} {
		p := gruFixture()
		mutate(&p)
		if m, err := NewGRU(2, p); m != nil || !errors.Is(err, ErrInvalid) {
			t.Fatal("accepted malformed gate")
		}
	}
	m, err := NewGRU(2, gruFixture())
	if err != nil {
		t.Fatal(err)
	}
	for _, seq := range [][]float64{nil, {1}, {1, 1, 1}, {1, math.NaN()}, {1, math.Inf(1)}, {1, -2.01}} {
		if v, err := m.Predict(seq); v != nil || !errors.Is(err, ErrInvalid) {
			t.Fatalf("accepted malformed input %v", seq)
		}
		if g, err := m.Gradients(seq, []float64{1, 1}); !reflect.DeepEqual(g, GRUGradient{}) ||
			!errors.Is(err, ErrInvalid) {
			t.Fatalf("accepted malformed gradient input %v", seq)
		}
	}
	input := []float64{2, -2}
	for _, target := range [][]float64{{1}, {1, 1, 1}, {1, math.NaN()}, {1, 2.01}} {
		if g, err := m.Gradients(input, target); !reflect.DeepEqual(g, GRUGradient{}) ||
			!errors.Is(err, ErrInvalid) {
			t.Fatalf("accepted malformed target %v", target)
		}
	}
	for _, rate := range []float64{-1, 0, math.Inf(-1), math.NaN()} {
		if next, _, err := m.SGD(input, input, rate); next != nil || !errors.Is(err, ErrInvalid) {
			t.Fatalf("accepted malformed learning rate %v", rate)
		}
	}
	for _, absent := range []*GRU{nil, {}} {
		if _, err := absent.Predict(input); !errors.Is(err, ErrInvalid) {
			t.Fatal("absent model accepts predictions")
		}
		if _, err := absent.Gradients(input, input); !errors.Is(err, ErrInvalid) {
			t.Fatal("absent model accepts gradients")
		}
		if next, _, err := absent.SGD(input, input, .05); next != nil || !errors.Is(err, ErrInvalid) {
			t.Fatal("absent model accepts SGD")
		}
		if !reflect.DeepEqual(absent.Parameters(), GRUParameters{}) {
			t.Fatal("absent model returns parameters")
		}
	}
	if _, err := m.Gradients(input, input); err != nil {
		t.Fatalf("rejected inclusive magnitude limit: %v", err)
	}
}

func TestGRUSharedReadOnlyModel(t *testing.T) {
	m, err := NewGRU(2, gruFixture())
	if err != nil {
		t.Fatal(err)
	}
	var wg sync.WaitGroup
	for i := 0; i < 6; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			next, g, err := m.SGD([]float64{.1, -.5}, []float64{.3, .4}, .05)
			if err != nil || next == nil || g.Loss <= 0 {
				t.Error("shared model update failed")
			}
		}()
	}
	wg.Wait()
}

func FuzzGRUBoundedTraining(f *testing.F) {
	f.Add(uint64(0), uint8(0), uint8(0))
	f.Add(uint64(1), uint8(7), uint8(15))
	f.Add(uint64(0x7ff8000000000010), uint8(2), uint8(7))
	f.Fuzz(func(t *testing.T, bits uint64, shape, count uint8) {
		width, steps := 1+int(shape%8), 1+int(count%16)
		newGate := func() GRUGate {
			return GRUGate{make([]float64, width), make([]float64, width*width), make([]float64, width)}
		}
		p := GRUParameters{newGate(), newGate(), newGate()}
		rng := rand.New(rand.NewSource(int64(bits)))
		input, target := make([]float64, steps), make([]float64, width)
		for _, group := range append(gruParts(p), input, target) {
			for i := range group {
				group[i] = rng.Float64() - .5
			}
		}
		x := math.Float64frombits(bits)
		p.Reset.Input[0] = x
		net, err := NewGRU(steps, p)
		if math.IsNaN(x) || math.IsInf(x, 0) || x < -2 || x > 2 {
			if net != nil || !errors.Is(err, ErrInvalid) {
				t.Fatal("invalid parameter bits accepted")
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		g, err := net.Gradients(input, target)
		if err != nil || math.Abs(g.Loss-gruReferenceLoss(p, input, target)) > 2e-15 {
			t.Fatalf("loss or validation disagreement: %v", err)
		}
		_, _, err = net.SGD(input, target, .05)
		if err != nil && !errors.Is(err, ErrInvalid) {
			t.Fatal(err)
		}
		if math.Float64bits(net.Parameters().Reset.Input[0]) != bits {
			t.Fatal("original model parameter bits changed")
		}
	})
}
