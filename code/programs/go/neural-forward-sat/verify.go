package neuralforwardsat

import (
	"fmt"
	"slices"

	vm "github.com/adhithyan15/coding-adventures/code/packages/go/neural-graph-vm"
	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-network"
	sat "github.com/adhithyan15/coding-adventures/code/packages/go/sat-solver"
)

var names = [nodeCount]string{"a", "b", "c"}

type fixture struct {
	mask    uint8
	input   int
	weights [9]int
}

func example(mask uint8) fixture {
	return fixture{mask: mask, input: -2, weights: [9]int{1, -2, 3, 2, -1, 1, 3, 0, -2}}
}

func (f fixture) graph() *nn.Graph {
	graph := nn.NewGraph("bounded-forward-order")
	nn.AddInput(graph, "x", "x", nil)
	for i, name := range names {
		nn.AddWeightedSum(graph, name, []nn.WeightedInput{{
			From: "x", Weight: float64(f.weights[i]), EdgeID: "x-" + name,
		}}, nil)
		nn.AddOutput(graph, "out-"+name, name, name, nil, "output-"+name)
	}
	for i, arc := range possibleEdges {
		if f.mask&(1<<i) != 0 {
			from, to := names[arc.from], names[arc.to]
			graph.AddEdge(from, to, float64(f.weights[nodeCount+i]), nil, from+"-"+to)
		}
	}
	return graph
}

func (f fixture) evaluate(order [nodeCount]int) [nodeCount]int {
	var values [nodeCount]int
	for _, node := range order {
		values[node] = f.input * f.weights[node]
		for i, arc := range possibleEdges {
			if arc.to == node && f.mask&(1<<i) != 0 {
				values[node] += values[arc.from] * f.weights[nodeCount+i]
			}
		}
	}
	return values
}

func emittedOrder(module vm.Module) ([nodeCount]int, error) {
	var order [nodeCount]int
	if len(module.Functions) != 1 || module.Functions[0].Kind != "forward" {
		return order, fmt.Errorf("expected one forward function")
	}
	size := 0
	for _, instruction := range module.Functions[0].Instructions {
		if instruction.Op != vm.Add {
			continue
		}
		node := slices.Index(names[:], instruction.SourceNode)
		if node < 0 || size == len(order) {
			return order, fmt.Errorf("unexpected weighted instruction for %q", instruction.SourceNode)
		}
		order[size] = node
		size++
	}
	if size != len(order) {
		return order, fmt.Errorf("expected %d weighted instructions, got %d", len(order), size)
	}
	return order, nil
}

// Verify the result before compiling. In particular an UNKNOWN status or an
// invalid witness cannot count as evidence that a graph is cyclic.
func verify(f fixture, solve solverFunc) (bool, error) {
	referenceOrder, hasOrder := permutationOracle(f.mask)
	status, model, err := solve(scheduleCNF(f.mask))
	if err != nil {
		return false, fmt.Errorf("solve forward order: %w", err)
	}
	switch status {
	case sat.SolveSat:
		if err := verifyWitness(f.mask, model); err != nil {
			return false, err
		}
	case sat.SolveUnsat:
	default:
		return false, fmt.Errorf("unexpected solver result %q", status)
	}
	if (status == sat.SolveSat) != hasOrder {
		return false, fmt.Errorf("solver and permutation oracle disagree on %06b", f.mask)
	}

	module, err := vm.CompileNeuralGraphToBytecode(f.graph())
	if !hasOrder {
		if err == nil {
			return false, fmt.Errorf("compiler accepted cyclic mask %06b", f.mask)
		}
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("compile acyclic mask %06b: %w", f.mask, err)
	}
	order, err := emittedOrder(module)
	if err != nil {
		return false, err
	}
	if !respectsEdges(f.mask, order) {
		return false, fmt.Errorf("compiler emitted illegal order %v for %06b", order, f.mask)
	}
	actual, err := vm.RunNeuralBytecodeForward(module, map[string]float64{"x": float64(f.input)})
	if err != nil {
		return false, fmt.Errorf("run forward: %w", err)
	}
	if len(actual) != len(names) {
		return false, fmt.Errorf("expected %d named outputs, got %d", len(names), len(actual))
	}
	expected := f.evaluate(referenceOrder)
	for i, name := range names {
		if value, ok := actual[name]; !ok || value != float64(expected[i]) {
			return false, fmt.Errorf("output %q for %06b was %v (present=%t), want %d", name, f.mask, value, ok, expected[i])
		}
	}
	return true, nil
}
