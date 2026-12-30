package neuralgraphvm

import (
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"fmt"
	"math"

	neuralnetwork "github.com/adhithyan15/coding-adventures/code/packages/go/neural-network"
)

// ScalarParameterValues places x's weight and the constant edge's bias in
// their topology-defined roles, independent of parameter ID sort order.
type ScalarParameterValues struct {
	Weight, Bias float64
}

// ScalarParameterBinding records the graph-assigned ID and initial value.
type ScalarParameterBinding struct {
	ID           string
	InitialValue float64
}

// ScalarTrainingInstruction is a detached view of one instruction. Register
// names describe intermediate binary64 values; ParameterID identifies a load
// from one of the two compiled bindings.
type ScalarTrainingInstruction struct {
	Op               Opcode
	Dst, Left, Right string
	ParameterID      string
	Literal          float64
}

// ScalarTrainingModule is a compiler-owned scalar CPU training program. Its
// public views are copies, and the forward-only Module is a separate type.
type ScalarTrainingModule struct {
	bindings [2]ScalarParameterBinding
	identity [sha256.Size]byte
	code     []ScalarTrainingInstruction
}

// Bindings returns detached bindings in weight, bias order.
func (module ScalarTrainingModule) Bindings() [2]ScalarParameterBinding { return module.bindings }

// ModelID returns the NN58 graph identity, or an empty string for a zero module.
func (module ScalarTrainingModule) ModelID() string {
	if module.code == nil {
		return ""
	}
	return hex.EncodeToString(module.identity[:])
}

// Instructions returns a detached copy of the closed CPU bytecode.
func (module ScalarTrainingModule) Instructions() []ScalarTrainingInstruction {
	return append([]ScalarTrainingInstruction(nil), module.code...)
}

// ScalarTrainingConfig seeds one fixed-rate, fixed-order SGD state.
type ScalarTrainingConfig struct {
	LearningRate     float64
	SequenceID       string
	InitialGradients ScalarParameterValues
}

// ScalarTrainingState owns two binary64 parameters, two gradient buffers and
// the metadata needed to replay plain SGD from a completed sample boundary.
// It is a value: an operation never writes into another copy.
type ScalarTrainingState struct {
	identity              [sha256.Size]byte
	parameters, gradients ScalarParameterValues
	rate                  float64
	sequence              string
	index                 uint32
}

// Parameters returns the current weights in role order.
func (state ScalarTrainingState) Parameters() ScalarParameterValues { return state.parameters }

// Gradients returns the incoming gradient buffers. A completed step resets both.
func (state ScalarTrainingState) Gradients() ScalarParameterValues { return state.gradients }

// Cursor returns the sequence ID and next sample index.
func (state ScalarTrainingState) Cursor() (string, uint32) { return state.sequence, state.index }

// ScalarTrainingSample declares the sample and its expected sequence position.
type ScalarTrainingSample struct {
	X, Target  float64
	SequenceID string
	Index      uint32
}

// ScalarTrainingResult records the prediction and loss before updating the
// parameters, current gradient contributions and gradients used by SGD.
type ScalarTrainingResult struct {
	Prediction, Loss                float64
	Gradients, AccumulatedGradients ScalarParameterValues
}

// ErrScalarTrainingNumeric identifies a non-finite intermediate in the VM.
var ErrScalarTrainingNumeric = errors.New("non-finite scalar training result")

const scalarTerminalIndex = 1<<31 - 1

func scalarFinite(value float64) bool { return !math.IsNaN(value) && !math.IsInf(value, 0) }

func scalarASCII(id string) bool {
	if len(id) == 0 || len(id) > 64 {
		return false
	}
	for i := 0; i < len(id); i++ {
		if id[i] == 0 || id[i] > 127 {
			return false
		}
	}
	return true
}

func scalarPropertiesMatch(properties, expected neuralnetwork.PropertyBag) bool {
	if len(properties) != len(expected) {
		return false
	}
	for key, value := range expected {
		if properties[key] != value {
			return false
		}
	}
	return true
}

// CompileScalarTraining admits only the four-node NN58 affine graph. The
// constant edge contributes the bias parameter, so the bytecode loads that
// parameter directly and never consults the graph during execution.
func CompileScalarTraining(graph *neuralnetwork.Graph) (ScalarTrainingModule, error) {
	if graph == nil || graph.MultiDirectedGraph == nil {
		return ScalarTrainingModule{}, CompileError{Message: "scalar training requires a graph"}
	}
	graphProperties := graph.GraphProperties()
	expectedGraph := neuralnetwork.PropertyBag{"nn.version": "0"}
	if name, ok := graphProperties["nn.name"].(string); ok {
		expectedGraph["nn.name"] = name
	}
	if !scalarPropertiesMatch(graphProperties, expectedGraph) {
		return ScalarTrainingModule{}, CompileError{Message: "unsupported scalar training graph properties"}
	}
	if len(graph.Nodes()) != 4 || len(graph.Edges()) != 3 {
		return ScalarTrainingModule{}, CompileError{Message: "scalar training requires four nodes and three edges"}
	}
	nodes := []struct {
		name       string
		properties neuralnetwork.PropertyBag
	}{
		{"x", neuralnetwork.PropertyBag{"nn.op": "input", "nn.input": "x"}},
		{"one", neuralnetwork.PropertyBag{"nn.op": "constant", "nn.value": 1.0}},
		{"affine", neuralnetwork.PropertyBag{"nn.op": "weighted_sum"}},
		{"y", neuralnetwork.PropertyBag{"nn.op": "output", "nn.output": "y"}},
	}
	for _, node := range nodes {
		properties, err := graph.MultiDirectedGraph.NodeProperties(node.name)
		if err != nil || !scalarPropertiesMatch(properties, node.properties) {
			return ScalarTrainingModule{}, CompileError{Message: fmt.Sprintf("invalid scalar training node %q", node.name)}
		}
	}

	// Map by endpoints, then interpret the two affine inputs by role.
	edges := make(map[[2]string]neuralnetwork.Edge, 3)
	for _, edge := range graph.Edges() {
		endpoint := [2]string{edge.From, edge.To}
		if _, duplicate := edges[endpoint]; duplicate {
			return ScalarTrainingModule{}, CompileError{Message: "duplicate scalar training edge"}
		}
		edges[endpoint] = edge
	}
	output, exists := edges[[2]string{"affine", "y"}]
	if !exists {
		return ScalarTrainingModule{}, CompileError{Message: "missing scalar training output edge"}
	}
	properties, _ := graph.EdgeProperties(output.ID)
	if !scalarPropertiesMatch(properties, neuralnetwork.PropertyBag{"weight": 1.0}) {
		return ScalarTrainingModule{}, CompileError{Message: "scalar training output edge must be unit weight and unannotated"}
	}
	var module ScalarTrainingModule
	identity := []byte("NN58-model-v1\x00")
	for slot, from := range []string{"x", "one"} {
		edge, exists := edges[[2]string{from, "affine"}]
		if !exists {
			return ScalarTrainingModule{}, CompileError{Message: "missing scalar training parameter edge"}
		}
		properties, _ := graph.EdgeProperties(edge.ID)
		id, _ := properties["nn.param"].(string)
		if !scalarASCII(id) || !scalarFinite(edge.Weight) || !scalarPropertiesMatch(properties,
			neuralnetwork.PropertyBag{"weight": edge.Weight, "nn.trainable": true, "nn.param": id}) {
			return ScalarTrainingModule{}, CompileError{Message: fmt.Sprintf("invalid scalar training parameter on %q edge", from)}
		}
		module.bindings[slot] = ScalarParameterBinding{ID: id, InitialValue: edge.Weight}
		identity = append(identity, "wb"[slot], 0)
		identity = append(identity, id...)
		identity = append(identity, 0)
		identity = binary.BigEndian.AppendUint64(identity, math.Float64bits(edge.Weight))
	}
	if module.bindings[0].ID == module.bindings[1].ID {
		return ScalarTrainingModule{}, CompileError{Message: "scalar training parameter IDs must be distinct"}
	}
	module.identity = sha256.Sum256(identity)
	module.code = scalarTrainingCode(module.bindings[0].ID, module.bindings[1].ID)
	return module, nil
}

const (
	loadScalarParam    Opcode = "LOAD_PARAM"
	loadScalarTarget   Opcode = "LOAD_TARGET"
	loadScalarGradient Opcode = "LOAD_GRADIENT"
	loadScalarRate     Opcode = "LOAD_RATE"
	subScalar          Opcode = "SUB"
	applyScalarSGD     Opcode = "APPLY_SGD"
)

const scalarForwardInstructions = 6

// There is exactly one program shape. Every temporary is named so callers
// can inspect both gradient paths and see that APPLY_SGD follows both
// candidate calculations. Go's value result publishes the two writes together.
func scalarTrainingCode(weightID, biasID string) []ScalarTrainingInstruction {
	return []ScalarTrainingInstruction{
		{Op: LoadInput, Dst: "x"},
		{Op: loadScalarParam, Dst: "w", ParameterID: weightID},
		{Op: loadScalarParam, Dst: "b", ParameterID: biasID},
		{Op: Mul, Dst: "wx", Left: "w", Right: "x"},
		{Op: Add, Dst: "affine", Left: "wx", Right: "b"},
		{Op: StoreOutput, Dst: "prediction", Left: "affine"},
		{Op: loadScalarTarget, Dst: "target"},
		{Op: subScalar, Dst: "residual", Left: "prediction", Right: "target"},
		{Op: Mul, Dst: "loss", Left: "residual", Right: "residual"},
		{Op: LoadConst, Dst: "two", Literal: 2},
		{Op: Mul, Dst: "db", Left: "two", Right: "residual"},
		{Op: Mul, Dst: "dw", Left: "db", Right: "x"},
		{Op: loadScalarGradient, Dst: "prior_dw", ParameterID: weightID},
		{Op: loadScalarGradient, Dst: "prior_db", ParameterID: biasID},
		{Op: Add, Dst: "sum_dw", Left: "prior_dw", Right: "dw"},
		{Op: Add, Dst: "sum_db", Left: "prior_db", Right: "db"},
		{Op: loadScalarRate, Dst: "rate"},
		{Op: Mul, Dst: "delta_w", Left: "rate", Right: "sum_dw"},
		{Op: subScalar, Dst: "next_w", Left: "w", Right: "delta_w"},
		{Op: Mul, Dst: "delta_b", Left: "rate", Right: "sum_db"},
		{Op: subScalar, Dst: "next_b", Left: "b", Right: "delta_b"},
		{Op: applyScalarSGD, Left: "next_w", Right: "next_b"},
	}
}

// StartScalarTraining creates a fresh state at index zero.
func StartScalarTraining(module ScalarTrainingModule, config ScalarTrainingConfig) (ScalarTrainingState, error) {
	if module.code == nil {
		return ScalarTrainingState{}, errors.New("missing compiled scalar training module")
	}
	if !scalarASCII(config.SequenceID) || !scalarFinite(config.LearningRate) || config.LearningRate <= 0 {
		return ScalarTrainingState{}, errors.New("invalid scalar training sequence ID or learning rate")
	}
	incoming := config.InitialGradients
	if !scalarFinite(incoming.Weight) || !scalarFinite(incoming.Bias) {
		return ScalarTrainingState{}, errors.New("invalid scalar training gradient seed")
	}
	// Normalize zero so checkpoints can omit both zero gradient buffers.
	if incoming.Weight == 0 {
		incoming.Weight = 0
	}
	if incoming.Bias == 0 {
		incoming.Bias = 0
	}
	return ScalarTrainingState{
		identity: module.identity, rate: config.LearningRate, sequence: config.SequenceID,
		parameters: ScalarParameterValues{Weight: module.bindings[0].InitialValue, Bias: module.bindings[1].InitialValue},
		gradients:  incoming,
	}, nil
}

func (module ScalarTrainingModule) matches(state ScalarTrainingState) bool {
	return module.code != nil && state.sequence != "" && module.identity == state.identity
}

// RunScalarTrainingForward executes the affine forward prefix against state.
func RunScalarTrainingForward(module ScalarTrainingModule, state ScalarTrainingState, x float64) (float64, error) {
	if !module.matches(state) || !scalarFinite(x) {
		return 0, errors.New("invalid scalar training state or input")
	}
	values, _, err := executeScalarTraining(module.code[:scalarForwardInstructions], module, state, ScalarTrainingSample{X: x})
	return values["prediction"], err
}

// RunScalarTrainingStep executes one sample and returns the original state on
// error. The input state is unchanged even when a late candidate overflows.
func RunScalarTrainingStep(module ScalarTrainingModule, state ScalarTrainingState, sample ScalarTrainingSample) (ScalarTrainingState, ScalarTrainingResult, error) {
	if !module.matches(state) {
		return state, ScalarTrainingResult{}, errors.New("invalid scalar training state")
	}
	if !scalarFinite(sample.X) || !scalarFinite(sample.Target) {
		return state, ScalarTrainingResult{}, errors.New("scalar training sample must be finite")
	}
	if sample.SequenceID != state.sequence || sample.Index != state.index || sample.Index >= scalarTerminalIndex {
		return state, ScalarTrainingResult{}, errors.New("invalid scalar training sample cursor")
	}
	values, next, err := executeScalarTraining(module.code, module, state, sample)
	if err != nil {
		return state, ScalarTrainingResult{}, err
	}
	state.parameters = next
	state.gradients = ScalarParameterValues{}
	state.index++
	return state, ScalarTrainingResult{
		Prediction: values["prediction"], Loss: values["loss"],
		Gradients:            ScalarParameterValues{Weight: values["dw"], Bias: values["db"]},
		AccumulatedGradients: ScalarParameterValues{Weight: values["sum_dw"], Bias: values["sum_db"]},
	}, nil
}

func executeScalarTraining(code []ScalarTrainingInstruction, module ScalarTrainingModule, state ScalarTrainingState, sample ScalarTrainingSample) (map[string]float64, ScalarParameterValues, error) {
	values := make(map[string]float64, len(code))
	readParameter := func(pair ScalarParameterValues, id string) float64 {
		if id == module.bindings[0].ID {
			return pair.Weight
		}
		return pair.Bias
	}
	var next ScalarParameterValues
	for _, instruction := range code {
		left, right := values[instruction.Left], values[instruction.Right]
		var result float64
		switch instruction.Op {
		case LoadInput:
			result = sample.X
		case loadScalarTarget:
			result = sample.Target
		case LoadConst:
			result = instruction.Literal
		case loadScalarParam:
			result = readParameter(state.parameters, instruction.ParameterID)
		case loadScalarGradient:
			result = readParameter(state.gradients, instruction.ParameterID)
		case loadScalarRate:
			result = state.rate
		case Mul:
			result = float64(left * right)
		case Add:
			result = float64(left + right)
		case subScalar:
			result = float64(left - right)
		case StoreOutput:
			result = left
		case applyScalarSGD:
			next = ScalarParameterValues{Weight: left, Bias: right}
			continue
		default:
			return nil, ScalarParameterValues{}, fmt.Errorf("unsupported scalar training opcode %q", instruction.Op)
		}
		if !scalarFinite(result) {
			return nil, ScalarParameterValues{}, fmt.Errorf("%w: %s", ErrScalarTrainingNumeric, instruction.Dst)
		}
		values[instruction.Dst] = result
	}
	return values, next, nil
}
