package neuralframework

import (
	"errors"
	"math"
	"math/rand"
	"reflect"
	"testing"
)

func lstmFixture() LSTMParameters {
	return LSTMParameters{
		Input:     LSTMGate{[]float64{.3, -.7}, []float64{.1, .4, -.15, .2}, []float64{-1.2, 1.8}},
		Forget:    LSTMGate{[]float64{-.5, .4}, []float64{.3, .25, .5, -.4}, []float64{1.2, 1.2}},
		Candidate: LSTMGate{[]float64{1.2, -.8}, []float64{.3, 1.4, -.5, .25}, []float64{.7, -.2}},
		Read:      LSTMGate{[]float64{.7, -1.5}, []float64{-.2, .6, .5, -.1}, []float64{-.8, .6}},
	}
}

func lstmTestParts(p LSTMParameters) [][]float64 {
	return [][]float64{
		p.Input.Input, p.Input.Recurrent, p.Input.Bias,
		p.Forget.Input, p.Forget.Recurrent, p.Forget.Bias,
		p.Candidate.Input, p.Candidate.Recurrent, p.Candidate.Bias,
		p.Read.Input, p.Read.Recurrent, p.Read.Bias,
	}
}

func lstmLogistic(z float64) float64 { return 1 / (1 + math.Exp(-z)) }

// This oracle uses destination-first loops and does not call the production
// activation, storage, propagation, or update functions.
func lstmReference(p LSTMParameters, input []float64, squash bool) LSTMTrace {
	w := len(p.Input.Bias)
	hidden, cell := make([]float64, w), make([]float64, w)
	out := LSTMTrace{Cells: make(Grid, len(input)), Hidden: make(Grid, len(input))}
	for step, sample := range input {
		project := func(g LSTMGate, dest int) float64 {
			total := g.Bias[dest] + sample*g.Input[dest]
			for source, old := range hidden {
				total += g.Recurrent[source*w+dest] * old
			}
			return total
		}
		h, c := make([]float64, w), make([]float64, w)
		for dest := range c {
			old := cell[dest]
			if squash {
				old = math.Tanh(old)
			}
			retain := lstmLogistic(project(p.Forget, dest))
			write := lstmLogistic(project(p.Input, dest))
			content := math.Tanh(project(p.Candidate, dest))
			c[dest] = retain*old + write*content
			h[dest] = lstmLogistic(project(p.Read, dest)) * math.Tanh(c[dest])
		}
		out.Cells[step], out.Hidden[step] = c, h
		cell, hidden = c, h
	}
	return out
}

func lstmReferenceLoss(p LSTMParameters, input, target []float64) float64 {
	states := lstmReference(p, input, false).Hidden
	var loss float64
	for dest, expected := range target {
		residual := states[len(states)-1][dest] - expected
		loss += residual * residual / 2
	}
	return loss
}

func TestLSTMChronologicalCellAndHiddenMatchIndependentF64(t *testing.T) {
	p := lstmFixture()
	x := []float64{.85, -.2, .65, .35}
	m, err := NewLSTM(len(x), p)
	if err != nil {
		t.Fatal(err)
	}
	got, err := m.Predict(x)
	if err != nil {
		t.Fatal(err)
	}
	want := lstmReference(p, x, false)
	for i := range x {
		for j := 0; j < 2; j++ {
			if math.Abs(got.Cells[i][j]-want.Cells[i][j]) > 2e-15 ||
				math.Abs(got.Hidden[i][j]-want.Hidden[i][j]) > 2e-15 {
				t.Fatalf("step %d channel %d mismatches independent reference", i, j)
			}
		}
	}
	p.Input, p.Forget = p.Forget, p.Input
	wrongGate := lstmReference(p, x, false)
	wrongCarry := lstmReference(lstmFixture(), x, true)
	for _, wrong := range []LSTMTrace{wrongGate, wrongCarry} {
		if math.Abs(got.Cells[3][1]-wrong.Cells[3][1]) < .025 ||
			math.Abs(got.Hidden[3][1]-wrong.Hidden[3][1]) < .004 {
			t.Fatal("fixture does not detect an invalid cell recurrence")
		}
	}
	changed, err := m.Predict([]float64{.85, -.2, .65, -1.1})
	if err != nil || !reflect.DeepEqual(got.Cells[:3], changed.Cells[:3]) ||
		!reflect.DeepEqual(got.Hidden[:3], changed.Hidden[:3]) ||
		reflect.DeepEqual(got.Hidden[3], changed.Hidden[3]) {
		t.Fatal("LSTM trace is not causal")
	}
}

func TestLSTMRawCellAdjointSurvivesNearClosedReadAndWrite(t *testing.T) {
	p := LSTMParameters{
		Input:     LSTMGate{[]float64{2}, []float64{0}, []float64{-2}},
		Forget:    LSTMGate{[]float64{-2}, []float64{0}, []float64{2}},
		Candidate: LSTMGate{[]float64{.3}, []float64{0}, []float64{.6}},
		Read:      LSTMGate{[]float64{2}, []float64{0}, []float64{-2}},
	}
	x := []float64{2, -2, -2, -2, -2}
	target := []float64{-.7}
	m, err := NewLSTM(len(x), p)
	if err != nil {
		t.Fatal(err)
	}
	states, err := m.Predict(x)
	if err != nil {
		t.Fatal(err)
	}
	// Every late affine candidate is exactly zero. The nearly closed read
	// gates expose only a small fraction of the still-large raw cell.
	for i := 1; i < len(x); i++ {
		if states.Cells[i][0] < .7 || states.Hidden[i][0] > .002 {
			t.Fatalf("lost retained raw cell at step %d: c=%g h=%g", i, states.Cells[i][0], states.Hidden[i][0])
		}
	}
	activation := math.Tanh(1.2)
	cell := lstmLogistic(2) * activation
	derivative := lstmLogistic(2) * (1 - activation*activation) * 2
	retain, closed := lstmLogistic(6), lstmLogistic(-6)
	for i := 1; i < len(x); i++ {
		cell *= retain
		derivative = retain*derivative - 2*closed
	}
	squashed := math.Tanh(cell)
	lastFactor := (closed*squashed - target[0]) * closed * (1 - squashed*squashed)
	want := lastFactor * derivative
	// Discarding the cell adjoint would leave only the terminal write
	// derivative, even though that write adds zero to the primal cell.
	wrong := -2 * closed * lastFactor
	got, err := m.Gradients(x, target)
	if err != nil || math.Abs(got.Parameters.Candidate.Input[0]-want) > 2e-15 ||
		math.Abs(got.Parameters.Candidate.Input[0]-wrong) < .0003 {
		t.Fatalf("raw cell gradient was lost: got %v expected %.17g detached %.17g error %v", got.Parameters, want, wrong, err)
	}
}

func TestLSTMAllSharedParameterAdjointsAgainstIndependentDifferences(t *testing.T) {
	rng := rand.New(rand.NewSource(2085311))
	for _, shape := range [][2]int{{1, 1}, {2, 3}, {2, 6}, {4, 8}, {8, 16}} {
		w, steps := shape[0], shape[1]
		gate := func() LSTMGate {
			return LSTMGate{make([]float64, w), make([]float64, w*w), make([]float64, w)}
		}
		p := LSTMParameters{gate(), gate(), gate(), gate()}
		x, target := make([]float64, steps), make([]float64, w)
		for _, block := range append(lstmTestParts(p), x, target) {
			for i := range block {
				block[i] = rng.Float64() - .5
			}
		}
		m, err := NewLSTM(steps, p)
		if err != nil {
			t.Fatal(err)
		}
		g, err := m.Gradients(x, target)
		if err != nil || math.Abs(g.Loss-lstmReferenceLoss(p, x, target)) > 2e-15 {
			t.Fatalf("shape %v initial loss %g error %v", shape, g.Loss, err)
		}
		adjoints := lstmTestParts(g.Parameters)
		for i, block := range lstmTestParts(p) {
			for j, v := range block {
				const eps = 2e-6
				block[j] = v + eps
				upper := lstmReferenceLoss(p, x, target)
				block[j] = v - eps
				lower := lstmReferenceLoss(p, x, target)
				block[j] = v
				if want := (upper - lower) / (2 * eps); math.Abs(adjoints[i][j]-want) > 2e-9 {
					t.Fatalf("shape %v gate block %d coordinate %d: %g vs %g", shape, i, j, adjoints[i][j], want)
				}
			}
		}
	}
}

func TestLSTMImmutableSGDRejectsLateStagedUpdateAndCanRetry(t *testing.T) {
	zero := math.Copysign(0, -1)
	neutral := LSTMGate{[]float64{zero}, []float64{zero}, []float64{zero}}
	p := LSTMParameters{
		Input: neutral, Forget: neutral,
		Candidate: LSTMGate{[]float64{0}, []float64{0}, []float64{.65}},
		Read:      LSTMGate{[]float64{0}, []float64{0}, []float64{1.95}},
	}
	m, err := NewLSTM(1, p)
	if err != nil {
		t.Fatal(err)
	}
	before := m.Parameters()
	p.Input.Input[0] = 2
	copied := m.Parameters()
	copied.Candidate.Bias[0] = -2
	if !reflect.DeepEqual(before, m.Parameters()) {
		t.Fatal("model aliases constructor or returned parameters")
	}
	x, target := []float64{.4}, []float64{2}
	g, err := m.Gradients(x, target)
	if err != nil {
		t.Fatal(err)
	}
	const invalid = 2
	if value := .65 - invalid*g.Parameters.Candidate.Bias[0]; value <= .65 || value > 2 {
		t.Fatalf("earlier changed candidate coefficient should be accepted: %g", value)
	}
	if value := 1.95 - invalid*g.Parameters.Read.Bias[0]; value <= 2 {
		t.Fatalf("late read coefficient must be rejected: %g", value)
	}
	next, rejected, err := m.SGD(x, target, invalid)
	if !errors.Is(err, ErrInvalid) || next != nil || !reflect.DeepEqual(rejected, LSTMGradient{}) ||
		!reflect.DeepEqual(before, m.Parameters()) || !math.Signbit(m.Parameters().Input.Input[0]) {
		t.Fatal("late failed update published partial state or lost signed zero")
	}
	const rate = .04
	next, accepted, err := m.SGD(x, target, rate)
	if err != nil || !reflect.DeepEqual(g, accepted) {
		t.Fatalf("valid retry differs from pre-update adjoints: %v", err)
	}
	params, adj := lstmTestParts(next.Parameters()), lstmTestParts(g.Parameters)
	for block, values := range lstmTestParts(before) {
		for j, value := range values {
			want := value - rate*adj[block][j]
			if math.Float64bits(params[block][j]) != math.Float64bits(want) {
				t.Fatalf("optimizer word %d/%d = %g, want %g", block, j, params[block][j], want)
			}
		}
	}
	update, err := next.Gradients(x, target)
	if err != nil || update.Loss >= g.Loss {
		t.Fatalf("local valid update failed to lower loss: %g, %v", update.Loss, err)
	}
	accepted.Parameters.Read.Bias[0] = math.NaN()
	oldTrace, err := m.Predict(x)
	if err != nil {
		t.Fatal(err)
	}
	oldTrace.Cells[0][0] = math.NaN()
	if math.IsNaN(oldTrace.Hidden[0][0]) || !reflect.DeepEqual(before, m.Parameters()) {
		t.Fatal("trace or adjoints alias model or another state")
	}
}

func TestLSTMRejectsMalformedAndUnboundedInputs(t *testing.T) {
	for _, steps := range []int{-1, 0, 17, math.MaxInt} {
		if net, err := NewLSTM(steps, lstmFixture()); net != nil || !errors.Is(err, ErrInvalid) {
			t.Fatalf("constructor accepted %d steps", steps)
		}
	}
	for _, invalidate := range []func(*LSTMParameters){
		func(p *LSTMParameters) { p.Input.Input = nil },
		func(p *LSTMParameters) { p.Input.Input = make([]float64, 9) },
		func(p *LSTMParameters) { p.Forget.Recurrent = p.Forget.Recurrent[:3] },
		func(p *LSTMParameters) { p.Forget.Bias = []float64{1} },
		func(p *LSTMParameters) { p.Candidate.Input[0] = math.NaN() },
		func(p *LSTMParameters) { p.Candidate.Recurrent[0] = math.Inf(-1) },
		func(p *LSTMParameters) { p.Read.Bias[1] = math.Nextafter(2, 3) },
	} {
		p := lstmFixture()
		invalidate(&p)
		if m, err := NewLSTM(2, p); m != nil || !errors.Is(err, ErrInvalid) {
			t.Fatal("invalid parameter survived constructor")
		}
	}
	m, err := NewLSTM(2, lstmFixture())
	if err != nil {
		t.Fatal(err)
	}
	for _, invalid := range [][]float64{nil, {1}, {1, 1, 1}, {math.NaN(), 0}, {0, math.Inf(-1)}, {-2.1, 0}} {
		if trace, err := m.Predict(invalid); !reflect.DeepEqual(trace, LSTMTrace{}) || !errors.Is(err, ErrInvalid) {
			t.Fatalf("accepted invalid samples %v", invalid)
		}
		if g, err := m.Gradients([]float64{2, -2}, invalid); !reflect.DeepEqual(g, LSTMGradient{}) || !errors.Is(err, ErrInvalid) {
			t.Fatalf("accepted invalid targets %v", invalid)
		}
		if g, err := m.Gradients(invalid, []float64{2, -2}); !reflect.DeepEqual(g, LSTMGradient{}) || !errors.Is(err, ErrInvalid) {
			t.Fatalf("accepted invalid gradient samples %v", invalid)
		}
	}
	for _, rate := range []float64{0, -1, math.NaN(), math.Inf(1)} {
		if next, _, err := m.SGD([]float64{2, -2}, []float64{2, -2}, rate); next != nil || !errors.Is(err, ErrInvalid) {
			t.Fatalf("accepted invalid rate %g", rate)
		}
	}
	for _, empty := range []*LSTM{nil, {}} {
		if _, err := empty.Predict([]float64{1, 0}); !errors.Is(err, ErrInvalid) {
			t.Fatal("absent model accepted inference")
		}
		if _, err := empty.Gradients([]float64{1, 0}, []float64{1, 0}); !errors.Is(err, ErrInvalid) {
			t.Fatal("absent model accepted gradients")
		}
		if next, _, err := empty.SGD([]float64{1, 0}, []float64{1, 0}, .1); next != nil || !errors.Is(err, ErrInvalid) {
			t.Fatal("absent model accepted learning")
		}
		if !reflect.DeepEqual(empty.Parameters(), LSTMParameters{}) {
			t.Fatal("absent model exposed coefficients")
		}
	}
}

func FuzzLSTMShapeValuesAndF64Oracle(f *testing.F) {
	f.Add(uint64(0), uint8(1), uint8(2))
	f.Add(uint64(0x4000000000000000), uint8(7), uint8(15))
	f.Add(uint64(0xfff8000000000012), uint8(2), uint8(7))
	f.Fuzz(func(t *testing.T, bits uint64, width, count uint8) {
		w, steps := 1+int(width%8), 1+int(count%16)
		gate := func() LSTMGate {
			return LSTMGate{make([]float64, w), make([]float64, w*w), make([]float64, w)}
		}
		p := LSTMParameters{gate(), gate(), gate(), gate()}
		seed := rand.New(rand.NewSource(int64(bits)))
		x, target := make([]float64, steps), make([]float64, w)
		for _, field := range append(lstmTestParts(p), x, target) {
			for i := range field {
				field[i] = seed.Float64() - .5
			}
		}
		v := math.Float64frombits(bits)
		p.Read.Bias[0] = v
		m, err := NewLSTM(steps, p)
		if !(v >= -2 && v <= 2) {
			if m != nil || !errors.Is(err, ErrInvalid) {
				t.Fatal("invalid coefficient accepted")
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		g, err := m.Gradients(x, target)
		if err != nil || math.Abs(g.Loss-lstmReferenceLoss(p, x, target)) > 2e-15 {
			t.Fatalf("bounded independent loss oracle disagrees: %v", err)
		}
		_, _, err = m.SGD(x, target, .02)
		if (err != nil && !errors.Is(err, ErrInvalid)) || math.Float64bits(m.Parameters().Read.Bias[0]) != bits {
			t.Fatal("immutable model violated by arbitrary bounded update")
		}
	})
}

func TestLSTMTrainingLearnsSignalFromSequencePrefix(t *testing.T) {
	teacher := LSTMParameters{
		Input:     LSTMGate{[]float64{.2}, []float64{.1}, []float64{.5}},
		Forget:    LSTMGate{[]float64{-.1}, []float64{.3}, []float64{1.25}},
		Candidate: LSTMGate{[]float64{.65}, []float64{.45}, []float64{.05}},
		Read:      LSTMGate{[]float64{-.11}, []float64{.18}, []float64{.8}},
	}
	seeded := LSTMParameters{
		Input:     LSTMGate{[]float64{.06}, []float64{-.1}, []float64{-.05}},
		Forget:    LSTMGate{[]float64{.04}, []float64{.03}, []float64{.2}},
		Candidate: LSTMGate{[]float64{.08}, []float64{-.04}, []float64{-.07}},
		Read:      LSTMGate{[]float64{.02}, []float64{.02}, []float64{.02}},
	}
	const steps = 4
	type example struct {
		x []float64
		y []float64
	}
	dataset := func(seed int64, n int) []example {
		rng := rand.New(rand.NewSource(seed))
		rows := make([]example, n)
		for i := range rows {
			x := make([]float64, steps)
			for j := range x {
				x[j] = 2.6*rng.Float64() - 1.3
			}
			rows[i] = example{x, lstmReference(teacher, x, false).Hidden[steps-1]}
		}
		return rows
	}
	learn, holdout := dataset(27, 192), dataset(918, 72)
	metric := func(m *LSTM, ablate bool) float64 {
		var loss float64
		for _, sample := range holdout {
			x := sample.x
			if ablate {
				x = []float64{0, 0, 0, x[steps-1]}
			}
			states, err := m.Predict(x)
			if err != nil {
				t.Fatal(err)
			}
			errValue := states.Hidden[steps-1][0] - sample.y[0]
			loss += .5 * errValue * errValue
		}
		return loss / float64(len(holdout))
	}
	m, err := NewLSTM(steps, seeded)
	if err != nil {
		t.Fatal(err)
	}
	initial := metric(m, false)
	for i := 0; i < 4096; i++ {
		rate := .10
		if i >= 3072 {
			rate = .04
		}
		row := learn[i%len(learn)]
		m, _, err = m.SGD(row.x, row.y, rate)
		if err != nil {
			t.Fatalf("step %d: %v", i, err)
		}
	}
	trained, ablated := metric(m, false), metric(m, true)
	t.Logf("held-out half squared loss initial=%g trained=%g prefix ablated=%g", initial, trained, ablated)
	if trained >= initial/4 || trained >= ablated/4 {
		t.Fatalf("learned model did not exploit sequence history: %g -> %g, ablated %g", initial, trained, ablated)
	}
}
