package neuralgraphvm_test

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math"
	"math/rand"
	"testing"

	vm "github.com/adhithyan15/coding-adventures/code/packages/go/neural-graph-vm"
)

func FuzzScalarTrainingCheckpoint(f *testing.F) {
	module := compileScalar(f, 0.75, -0.5)
	state := startScalar(f, module, 0.125, vm.ScalarParameterValues{})
	valid, err := vm.SerializeScalarTrainingState(module, state)
	if err != nil {
		f.Fatal(err)
	}
	badCursor := bytes.Clone(valid)
	binary.BigEndian.PutUint32(badCursor[64:68], 1<<31)
	terminal := bytes.Clone(valid)
	binary.BigEndian.PutUint32(terminal[64:68], 1<<31-1)
	badParameter := bytes.Clone(valid)
	binary.BigEndian.PutUint64(badParameter[48:56], math.Float64bits(math.NaN()))
	for _, seed := range [][]byte{nil, valid, valid[:len(valid)-1], badCursor, terminal, badParameter} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, checkpoint []byte) {
		detached, err := vm.RestoreScalarTrainingState(module, checkpoint)
		if err != nil {
			if detached != (vm.ScalarTrainingState{}) {
				t.Fatal("failed restore returned a partial state")
			}
			return
		}
		roundTrip, err := vm.SerializeScalarTrainingState(module, detached)
		if err != nil || !bytes.Equal(checkpoint, roundTrip) {
			t.Fatalf("accepted checkpoint of %d bytes does not round-trip: %v", len(checkpoint), err)
		}
		if detached.Gradients() != (vm.ScalarParameterValues{}) {
			t.Fatal("checkpoint restored nonzero gradient buffers")
		}
		sequence, cursor := detached.Cursor()
		if len(sequence) == 0 || len(sequence) > 64 || cursor > 1<<31-1 {
			t.Fatal("checkpoint restored invalid continuation metadata")
		}
		for i := range len(sequence) {
			if sequence[i] == 0 || sequence[i] > 127 {
				t.Fatal("checkpoint restored invalid sequence ID")
			}
		}
		if cursor == 1<<31-1 {
			sample := vm.ScalarTrainingSample{SequenceID: sequence, Index: cursor}
			if next, result, err := vm.RunScalarTrainingStep(module, detached, sample); err == nil || next != detached || result != (vm.ScalarTrainingResult{}) {
				t.Fatal("terminal cursor did not reject training atomically")
			}
		}
	})
}

func checkScalarTrainingFormula(t *testing.T, module vm.ScalarTrainingModule, sample, target, rate, priorWeight, priorBias float64) {
	t.Helper()
	finite := func(value float64) bool { return !math.IsNaN(value) && !math.IsInf(value, 0) }
	sequence := "ordered-demo"
	state, err := vm.StartScalarTraining(module, vm.ScalarTrainingConfig{
		SequenceID: sequence, LearningRate: rate, InitialGradients: vm.ScalarParameterValues{Weight: priorWeight, Bias: priorBias},
	})
	if rate <= 0 || !finite(rate) || !finite(priorWeight) || !finite(priorBias) {
		if err == nil || state != (vm.ScalarTrainingState{}) {
			t.Fatal("invalid training inputs created usable state")
		}
		return
	}
	if err != nil {
		t.Fatal(err)
	}
	next, result, err := vm.RunScalarTrainingStep(module, state, vm.ScalarTrainingSample{X: sample, Target: target, SequenceID: sequence})
	if !finite(sample) || !finite(target) {
		if err == nil || next != state || result != (vm.ScalarTrainingResult{}) {
			t.Fatal("invalid sample did not roll back atomically")
		}
		return
	}

	// This oracle uses separate binary64 operations in the scalar equations.
	// The VM executes the program compiled from graph topology independently.
	old := state.Parameters()
	priors := state.Gradients()
	product := float64(old.Weight * sample)
	prediction := float64(product + old.Bias)
	residual := float64(prediction - target)
	loss := float64(residual * residual)
	db := float64(2 * residual)
	dw := float64(db * sample)
	weightSum := float64(priors.Weight + dw)
	biasSum := float64(priors.Bias + db)
	weightDelta := float64(rate * weightSum)
	biasDelta := float64(rate * biasSum)
	weight := float64(old.Weight - weightDelta)
	bias := float64(old.Bias - biasDelta)
	for _, intermediate := range []float64{product, prediction, residual, loss, dw, db, weightSum, biasSum, weightDelta, biasDelta, weight, bias} {
		if !finite(intermediate) {
			if !errors.Is(err, vm.ErrScalarTrainingNumeric) || next != state || result != (vm.ScalarTrainingResult{}) {
				t.Fatalf("non-finite intermediate did not roll back atomically: %v", err)
			}
			return
		}
	}
	if err != nil {
		t.Fatal(err)
	}
	requireScalarBits(t, result.Prediction, prediction)
	requireScalarBits(t, result.Loss, loss)
	requireScalarBits(t, result.Gradients.Weight, dw)
	requireScalarBits(t, result.Gradients.Bias, db)
	requireScalarBits(t, result.AccumulatedGradients.Weight, weightSum)
	requireScalarBits(t, result.AccumulatedGradients.Bias, biasSum)
	requireScalarBits(t, next.Parameters().Weight, weight)
	requireScalarBits(t, next.Parameters().Bias, bias)
	id, index := next.Cursor()
	if id != sequence || index != 1 || next.Gradients() != (vm.ScalarParameterValues{}) {
		t.Fatal("successful step failed to advance once and clear both buffers")
	}
}

func TestScalarTrainingBoundedProperty(t *testing.T) {
	random := rand.New(rand.NewSource(47))
	between := func(radius float64) float64 { return (2*random.Float64() - 1) * radius }
	for range 256 {
		module := compileScalar(t, between(8), between(8))
		checkScalarTrainingFormula(t, module, between(8), between(16), (random.Float64()+1)/256, between(2), between(2))
	}
}

func FuzzScalarTrainingNumericStep(f *testing.F) {
	module := compileScalar(f, 0.75, -0.5)
	for _, seed := range [][5]float64{
		{2, -0.25, 0.125, 0.25, -0.125},
		{math.MaxFloat64, 0, 0.125, 0, 0},
		{0.125, -1, math.MaxFloat64, 0, 0},
		{math.NaN(), 1, 0.125, 0, 0},
		{math.SmallestNonzeroFloat64, 0, math.SmallestNonzeroFloat64, 0, 0},
		{0, 1, math.Inf(1), 0, 0},
	} {
		f.Add(math.Float64bits(seed[0]), math.Float64bits(seed[1]), math.Float64bits(seed[2]), math.Float64bits(seed[3]), math.Float64bits(seed[4]))
	}
	f.Fuzz(func(t *testing.T, sample, target, rate, weightSeed, biasSeed uint64) {
		checkScalarTrainingFormula(t, module, math.Float64frombits(sample), math.Float64frombits(target),
			math.Float64frombits(rate), math.Float64frombits(weightSeed), math.Float64frombits(biasSeed))
	})
}
