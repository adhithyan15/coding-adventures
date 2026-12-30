package neuralgraphvm_test

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"os"
	"strings"
	"testing"

	vm "github.com/adhithyan15/coding-adventures/code/packages/go/neural-graph-vm"
	neural "github.com/adhithyan15/coding-adventures/code/packages/go/neural-network"
)

func scalarGraph(t testing.TB, weight, bias float64) *neural.Graph {
	t.Helper()
	graph := neural.CreateNeuralGraph("go-scalar-training")
	neural.AddInput(graph, "x", "x", nil)
	if err := neural.AddConstant(graph, "one", 1, nil); err != nil {
		t.Fatal(err)
	}
	// The bias edge is authored first and its stable ID sorts first. Only
	// topology assigns weight and bias roles.
	neural.AddWeightedSum(graph, "affine", []neural.WeightedInput{
		{From: "one", Weight: bias, EdgeID: "bias-edge", Properties: neural.PropertyBag{"nn.trainable": true, "nn.param": "a-bias"}},
		{From: "x", Weight: weight, EdgeID: "weight-edge", Properties: neural.PropertyBag{"nn.trainable": true, "nn.param": "z-weight"}},
	}, nil)
	neural.AddOutput(graph, "y", "affine", "y", nil, "output-edge")
	return graph
}

func compileScalar(t testing.TB, weight, bias float64) vm.ScalarTrainingModule {
	t.Helper()
	module, err := vm.CompileScalarTraining(scalarGraph(t, weight, bias))
	if err != nil {
		t.Fatal(err)
	}
	return module
}

func startScalar(t testing.TB, module vm.ScalarTrainingModule, rate float64, gradients vm.ScalarParameterValues) vm.ScalarTrainingState {
	t.Helper()
	state, err := vm.StartScalarTraining(module, vm.ScalarTrainingConfig{LearningRate: rate, SequenceID: "ordered-demo", InitialGradients: gradients})
	if err != nil {
		t.Fatal(err)
	}
	return state
}

func requireScalarBits(t *testing.T, obtained, expected float64) {
	t.Helper()
	if math.Float64bits(obtained) != math.Float64bits(expected) {
		t.Fatalf("got %.17g (0x%x), want %.17g (0x%x)", obtained, math.Float64bits(obtained), expected, math.Float64bits(expected))
	}
}

func TestScalarTrainingGoLifecycle(t *testing.T) {
	graph := scalarGraph(t, 0.75, -0.5)
	module, err := vm.CompileScalarTraining(graph)
	if err != nil {
		t.Fatal(err)
	}
	bindings := module.Bindings()
	if bindings[0].ID != "z-weight" || bindings[1].ID != "a-bias" {
		t.Fatalf("unexpected bindings %v", bindings)
	}
	code := module.Instructions()
	if len(code) < 2 || code[0].Op != vm.LoadInput || code[len(code)-1].Op != "APPLY_SGD" {
		t.Fatalf("unexpected closed instruction stream %v", code)
	}
	code[0].Op = "unavailable"
	bindings[0].ID = "other"
	if module.Instructions()[0].Op != vm.LoadInput || module.Bindings()[0].ID != "z-weight" {
		t.Fatal("inspection can mutate the compiled module")
	}
	if err := graph.SetEdgeProperty("weight-edge", "weight", 999.0); err != nil {
		t.Fatal(err)
	}
	state := startScalar(t, module, 0.125, vm.ScalarParameterValues{Weight: 0.25, Bias: -0.125})
	old := state
	prediction, err := vm.RunScalarTrainingForward(module, state, 2)
	if err != nil || state != old {
		t.Fatalf("inference: %v, changed state: %v", err, state != old)
	}
	requireScalarBits(t, prediction, 1)
	if data, err := vm.SerializeScalarTrainingState(module, state); err == nil || data != nil {
		t.Fatal("accepted a checkpoint with nonzero incoming gradients")
	}
	sample := vm.ScalarTrainingSample{X: 2, Target: -0.25, SequenceID: "ordered-demo", Index: 0}
	next, result, err := vm.RunScalarTrainingStep(module, state, sample)
	if err != nil || state != old {
		t.Fatalf("training: %v, changed input state: %v", err, state != old)
	}
	requireScalarBits(t, result.Prediction, 1)
	requireScalarBits(t, result.Loss, 1.5625)
	requireScalarBits(t, result.Gradients.Weight, 5)
	requireScalarBits(t, result.Gradients.Bias, 2.5)
	requireScalarBits(t, result.AccumulatedGradients.Weight, 5.25)
	requireScalarBits(t, result.AccumulatedGradients.Bias, 2.375)
	requireScalarBits(t, next.Parameters().Weight, 0.09375)
	requireScalarBits(t, next.Parameters().Bias, -0.796875)
	sequence, index := next.Cursor()
	if sequence != "ordered-demo" || index != 1 || next.Gradients() != (vm.ScalarParameterValues{}) {
		t.Fatalf("wrong post-step metadata: %s %d %v", sequence, index, next.Gradients())
	}

	loss := func(weight, bias float64) float64 {
		residual := weight*sample.X + bias - sample.Target
		return residual * residual
	}
	h := 1e-6
	var differences = vm.ScalarParameterValues{
		Weight: (loss(0.75+h, -0.5) - loss(0.75-h, -0.5)) / (2 * h),
		Bias:   (loss(0.75, -0.5+h) - loss(0.75, -0.5-h)) / (2 * h),
	}
	if math.Abs(result.Gradients.Weight-differences.Weight) > 1e-9 || math.Abs(result.Gradients.Bias-differences.Bias) > 1e-9 {
		t.Fatalf("VM gradients %+v, central differences %+v", result.Gradients, differences)
	}
	checkpoint, err := vm.SerializeScalarTrainingState(module, next)
	if err != nil {
		t.Fatal(err)
	}
	detached, err := vm.RestoreScalarTrainingState(module, checkpoint)
	if err != nil || detached != next {
		t.Fatalf("restore state differs: %v %v", err, detached)
	}
	for index := range checkpoint {
		checkpoint[index] = 0 // restored state owns its sequence ID and numbers
	}
	sample.Index = 1
	sample.X = -0.25
	fromMemory, memoryResult, err := vm.RunScalarTrainingStep(module, next, sample)
	if err != nil {
		t.Fatal(err)
	}
	fromCheckpoint, checkpointResult, err := vm.RunScalarTrainingStep(module, detached, sample)
	if err != nil || fromMemory != fromCheckpoint || memoryResult != checkpointResult {
		t.Fatalf("replay differs: %v", err)
	}
}

func TestScalarTrainingGoOverflowRollsBackBothParameters(t *testing.T) {
	module := compileScalar(t, 0, 0)
	state := startScalar(t, module, 4e307, vm.ScalarParameterValues{})
	sample := vm.ScalarTrainingSample{X: 2, Target: -1, SequenceID: "ordered-demo"}
	next, _, err := vm.RunScalarTrainingStep(module, state, sample)
	if err != nil {
		t.Fatalf("valid SGD candidate must commit without a post-update forward check: %v", err)
	}
	requireScalarBits(t, next.Parameters().Weight, -1.6e308)
	requireScalarBits(t, next.Parameters().Bias, -8e307)
	if _, err := vm.RunScalarTrainingForward(module, next, sample.X); !errors.Is(err, vm.ErrScalarTrainingNumeric) {
		t.Fatalf("post-update inference overflow was not detected: %v", err)
	}

	state = startScalar(t, module, 1e308, vm.ScalarParameterValues{})
	// The VM has prepared a changed, finite weight when the bias delta overflows.
	sample.X = 0.125
	next, result, err := vm.RunScalarTrainingStep(module, state, sample)
	if !errors.Is(err, vm.ErrScalarTrainingNumeric) || next != state || result != (vm.ScalarTrainingResult{}) {
		t.Fatalf("late overflow changed state or returned results: next=%v result=%v error=%v", next, result, err)
	}
}

func TestScalarTrainingPythonFixture(t *testing.T) {
	data, err := os.ReadFile("testdata/scalar_training_python.json")
	if err != nil {
		t.Fatal(err)
	}
	var fixture struct {
		Source string `json:"source_commit"`
		Cases  []struct {
			Initial [5]float64
			ModelID string `json:"model_id"`
			Steps   [][10]float64
		}
	}
	if err := json.Unmarshal(data, &fixture); err != nil {
		t.Fatal(err)
	}
	if len(fixture.Cases) != 12 || fixture.Source != "8c166f97d2101c97baced703af671b4c0aac1347" {
		t.Fatal("unexpected fixture source or case count")
	}
	total := 0
	for caseIndex, fixtureCase := range fixture.Cases {
		total += len(fixtureCase.Steps)
		t.Run(fmt.Sprintf("case-%02d", caseIndex), func(t *testing.T) {
			initial := fixtureCase.Initial
			module := compileScalar(t, initial[0], initial[1])
			if module.ModelID() != fixtureCase.ModelID {
				t.Fatalf("model identity differs: %s != %s", module.ModelID(), fixtureCase.ModelID)
			}
			state := startScalar(t, module, initial[2], vm.ScalarParameterValues{Weight: initial[3], Bias: initial[4]})
			for index, expected := range fixtureCase.Steps {
				prediction, err := vm.RunScalarTrainingForward(module, state, expected[0])
				if err != nil {
					t.Fatal(err)
				}
				requireScalarBits(t, prediction, expected[2])
				sample := vm.ScalarTrainingSample{X: expected[0], Target: expected[1], SequenceID: "ordered-demo", Index: uint32(index)}
				next, actual, err := vm.RunScalarTrainingStep(module, state, sample)
				if err != nil {
					t.Fatal(err)
				}
				values := [8]float64{actual.Prediction, actual.Loss, actual.Gradients.Weight, actual.Gradients.Bias,
					actual.AccumulatedGradients.Weight, actual.AccumulatedGradients.Bias, next.Parameters().Weight, next.Parameters().Bias}
				for cell, actual := range values {
					requireScalarBits(t, actual, expected[cell+2])
				}
				state = next
			}
		})
	}
	if total != 45 {
		t.Fatalf("checked %d steps, want 45", total)
	}
}

func TestScalarTrainingGraphAdmission(t *testing.T) {
	for _, invalid := range []*neural.Graph{nil, {}} {
		if _, err := vm.CompileScalarTraining(invalid); err == nil {
			t.Fatal("accepted absent graph")
		}
	}
	setNode := func(graph *neural.Graph, node, key string, value any) {
		t.Helper()
		if err := graph.SetNodeProperty(node, key, value); err != nil {
			t.Fatal(err)
		}
	}
	setEdge := func(graph *neural.Graph, edge, key string, value any) {
		t.Helper()
		if err := graph.SetEdgeProperty(edge, key, value); err != nil {
			t.Fatal(err)
		}
	}
	removeEdge := func(graph *neural.Graph, edge string) {
		t.Helper()
		if err := graph.RemoveEdge(edge); err != nil {
			t.Fatal(err)
		}
	}
	for label, change := range map[string]func(*neural.Graph){
		"graph version":  func(g *neural.Graph) { g.SetGraphProperty("nn.version", 0) },
		"graph metadata": func(g *neural.Graph) { g.SetGraphProperty("nn.device", "gpu") },
		"extra node":     func(g *neural.Graph) { g.AddNode("extra", nil) },
		"missing node": func(g *neural.Graph) {
			removeEdge(g, "output-edge")
			if err := g.RemoveNode("y"); err != nil {
				t.Fatal(err)
			}
			g.AddEdge("affine", "other", 1, nil, "output-edge")
		},
		"integer constant": func(g *neural.Graph) { setNode(g, "one", "nn.value", 1) },
		"node annotation":  func(g *neural.Graph) { setNode(g, "affine", "nn.activation", []string{"tanh"}) },
		"duplicate endpoints": func(g *neural.Graph) {
			removeEdge(g, "weight-edge")
			g.AddEdge("one", "affine", 1, nil, "other-bias-edge")
		},
		"missing output":        func(g *neural.Graph) { removeEdge(g, "output-edge"); g.AddEdge("x", "y", 1, nil, "wrong-output") },
		"missing weight":        func(g *neural.Graph) { removeEdge(g, "weight-edge"); g.AddEdge("x", "y", 1, nil, "wrong-weight") },
		"weighted output":       func(g *neural.Graph) { setEdge(g, "output-edge", "weight", 2.0) },
		"annotated output":      func(g *neural.Graph) { setEdge(g, "output-edge", "port", "other") },
		"duplicate IDs":         func(g *neural.Graph) { setEdge(g, "weight-edge", "nn.param", "a-bias") },
		"empty ID":              func(g *neural.Graph) { setEdge(g, "weight-edge", "nn.param", "") },
		"unicode ID":            func(g *neural.Graph) { setEdge(g, "weight-edge", "nn.param", "é") },
		"NUL ID":                func(g *neural.Graph) { setEdge(g, "weight-edge", "nn.param", "a\x00b") },
		"long ID":               func(g *neural.Graph) { setEdge(g, "weight-edge", "nn.param", strings.Repeat("x", 65)) },
		"non-trainable":         func(g *neural.Graph) { setEdge(g, "weight-edge", "nn.trainable", false) },
		"extra edge annotation": func(g *neural.Graph) { setEdge(g, "weight-edge", "grad", "wrong") },
		"infinite weight":       func(g *neural.Graph) { setEdge(g, "weight-edge", "weight", math.Inf(1)) },
	} {
		t.Run(label, func(t *testing.T) {
			graph := scalarGraph(t, 0.75, -0.5)
			change(graph)
			if bad, err := vm.CompileScalarTraining(graph); err == nil || bad.ModelID() != "" {
				t.Fatalf("accepted malformed graph: %v", err)
			}
		})
	}
}

func TestScalarTrainingStateValidation(t *testing.T) {
	module := compileScalar(t, 0.75, -0.5)
	other := compileScalar(t, 0.5, -0.5)
	for _, config := range []vm.ScalarTrainingConfig{
		{SequenceID: "", LearningRate: 0.1},
		{SequenceID: "é", LearningRate: 0.1},
		{SequenceID: "a\x00b", LearningRate: 0.1},
		{SequenceID: strings.Repeat("a", 65), LearningRate: 0.1},
		{SequenceID: "active", LearningRate: 0},
		{SequenceID: "active", LearningRate: math.Inf(1)},
		{SequenceID: "active", LearningRate: 0.1, InitialGradients: vm.ScalarParameterValues{Weight: math.NaN()}},
	} {
		if _, err := vm.StartScalarTraining(module, config); err == nil {
			t.Fatalf("accepted invalid training config: %v", config)
		}
	}
	if _, err := vm.StartScalarTraining(vm.ScalarTrainingModule{}, vm.ScalarTrainingConfig{}); err == nil {
		t.Fatal("accepted zero-value module")
	}
	if _, err := vm.RunScalarTrainingForward(module, vm.ScalarTrainingState{}, 0); err == nil {
		t.Fatal("accepted zero-value training state")
	}
	state := startScalar(t, module, 0.1, vm.ScalarParameterValues{})
	if next, _, err := vm.RunScalarTrainingStep(other, state, vm.ScalarTrainingSample{}); err == nil || next != state {
		t.Fatal("training accepted a state from another model")
	}
	if _, err := vm.RunScalarTrainingForward(other, state, 0); err == nil {
		t.Fatal("accepted a state from another model")
	}
	if _, err := vm.RunScalarTrainingForward(module, state, math.Inf(-1)); err == nil {
		t.Fatal("accepted non-finite forward input")
	}
	for _, sample := range []vm.ScalarTrainingSample{
		{X: math.Inf(1), SequenceID: "ordered-demo"},
		{Target: math.NaN(), SequenceID: "ordered-demo"},
		{SequenceID: "other"},
		{SequenceID: "ordered-demo", Index: 1},
		{SequenceID: "ordered-demo", Index: 1 << 31},
	} {
		next, result, err := vm.RunScalarTrainingStep(module, state, sample)
		if err == nil || next != state || result != (vm.ScalarTrainingResult{}) {
			t.Fatalf("invalid sample changed state or returned outputs: %v", sample)
		}
	}
}

func TestScalarTrainingGoCheckpointBoundaries(t *testing.T) {
	module := compileScalar(t, math.Copysign(0, -1), -0.5)
	config := vm.ScalarTrainingConfig{LearningRate: 0.125, SequenceID: strings.Repeat("c", 64)}
	config.InitialGradients.Weight = math.Copysign(0, -1)
	state, err := vm.StartScalarTraining(module, config)
	if err != nil {
		t.Fatal(err)
	}
	requireScalarBits(t, state.Gradients().Weight, 0)
	valid, err := vm.SerializeScalarTrainingState(module, state)
	if err != nil || len(valid) != 133 {
		t.Fatalf("checkpoint bytes: %d, error %v", len(valid), err)
	}
	restored, err := vm.RestoreScalarTrainingState(module, valid)
	if err != nil {
		t.Fatal(err)
	}
	requireScalarBits(t, restored.Parameters().Weight, math.Copysign(0, -1))

	badFloat := func(offset int, value float64) []byte {
		data := bytes.Clone(valid)
		binary.BigEndian.PutUint64(data[offset:], math.Float64bits(value))
		return data
	}
	badByte := func(offset int, value byte) []byte {
		data := bytes.Clone(valid)
		data[offset] = value
		return data
	}
	for name, value := range map[string][]byte{
		"empty":               nil,
		"truncated":           valid[:len(valid)-1],
		"overlong":            append(bytes.Clone(valid), '!'),
		"wrong magic":         badByte(0, 0),
		"wrong model bytes":   badByte(8, valid[8]^1),
		"false string length": badByte(68, 1),
		"non-ASCII sequence":  badByte(70, 0xff),
		"NUL in sequence":     badByte(70, 0),
		"bad rate":            badFloat(40, -1),
		"NaN weight":          badFloat(48, math.NaN()),
		"infinite bias":       badFloat(56, math.Inf(1)),
		"oversize cursor":     badByte(64, 0x80),
	} {
		t.Run(name, func(t *testing.T) {
			if restored, err := vm.RestoreScalarTrainingState(module, value); err == nil || restored != (vm.ScalarTrainingState{}) {
				t.Fatalf("accepted malformed checkpoint: %v", err)
			}
		})
	}
	different := compileScalar(t, 0.25, -0.5)
	if _, err := vm.RestoreScalarTrainingState(different, valid); err == nil {
		t.Fatal("checkpoint could bind to a different weights/identity")
	}
	if data, err := vm.SerializeScalarTrainingState(different, state); err == nil || data != nil {
		t.Fatal("serializer accepted state from another model")
	}
	terminal := bytes.Clone(valid)
	binary.BigEndian.PutUint32(terminal[64:68], 1<<31-2)
	beforeTerminal, err := vm.RestoreScalarTrainingState(module, terminal)
	if err != nil {
		t.Fatal(err)
	}
	sample := vm.ScalarTrainingSample{X: 1, Target: 1, SequenceID: config.SequenceID, Index: 1<<31 - 2}
	atTerminal, _, err := vm.RunScalarTrainingStep(module, beforeTerminal, sample)
	if err != nil {
		t.Fatal(err)
	}
	_, cursor := atTerminal.Cursor()
	if cursor != 1<<31-1 {
		t.Fatalf("got cursor %d", cursor)
	}
	sample.Index = cursor
	if next, _, err := vm.RunScalarTrainingStep(module, atTerminal, sample); err == nil || next != atTerminal {
		t.Fatal("terminal cursor advanced")
	}
}
