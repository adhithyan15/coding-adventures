package neuralforwardsat

import (
	"fmt"

	sat "github.com/adhithyan15/coding-adventures/code/packages/go/sat-solver"
)

const nodeCount = 3
const variables = nodeCount * nodeCount

type edge struct{ from, to int }

var possibleEdges = [...]edge{{0, 1}, {0, 2}, {1, 0}, {1, 2}, {2, 0}, {2, 1}}

type solverFunc func([][]sat.Lit) (sat.SolveResult, []bool, error)

func literal(node, position int) sat.Lit {
	// The SAT solver packs the variable number above the low sign bit.
	return sat.Lit(2 * (node*nodeCount + position))
}

func exactlyOne(clauses [][]sat.Lit, choices [nodeCount]sat.Lit) [][]sat.Lit {
	clauses = append(clauses, choices[:])
	for i := range choices {
		for j := i + 1; j < len(choices); j++ {
			clauses = append(clauses, []sat.Lit{choices[i] ^ 1, choices[j] ^ 1})
		}
	}
	return clauses
}

// Rows assign each node one position. Columns prevent a shared position.
// An edge excludes assignments with the producer in a later or equal slot.
func scheduleCNF(mask uint8) [][]sat.Lit {
	var clauses [][]sat.Lit
	for i := range nodeCount {
		var row, column [nodeCount]sat.Lit
		for j := range nodeCount {
			row[j] = literal(i, j)
			column[j] = literal(j, i)
		}
		clauses = exactlyOne(clauses, row)
		clauses = exactlyOne(clauses, column)
	}
	for i, arc := range possibleEdges {
		if mask&(1<<i) == 0 {
			continue
		}
		for before := range nodeCount {
			for after := 0; after <= before; after++ {
				clauses = append(clauses, []sat.Lit{literal(arc.from, before) ^ 1, literal(arc.to, after) ^ 1})
			}
		}
	}
	return clauses
}

func solveWithSAT(clauses [][]sat.Lit) (sat.SolveResult, []bool, error) {
	solver, err := sat.NewSolver(sat.SolverConfig{
		MaxVars: variables, MaxClauses: 60, MaxClauseLiterals: 256, MaxStoredLiterals: 512,
	})
	if err != nil {
		return sat.SolveUnknown, nil, err
	}
	for _, clause := range clauses {
		if _, err := solver.AddClause(clause); err != nil {
			return sat.SolveUnknown, nil, err
		}
	}
	maxSteps := uint64(4096)
	status, err := solver.Solve(sat.SolverOptions{MaxSteps: &maxSteps})
	model, _ := solver.Model()
	return status, model, err
}

func respectsEdges(mask uint8, order [nodeCount]int) bool {
	positions := [nodeCount]int{-1, -1, -1}
	for position, node := range order {
		if node < 0 || node >= nodeCount || positions[node] >= 0 {
			return false
		}
		positions[node] = position
	}
	for i, arc := range possibleEdges {
		if mask&(1<<i) != 0 && positions[arc.from] >= positions[arc.to] {
			return false
		}
	}
	return true
}

func permutationOracle(mask uint8) ([nodeCount]int, bool) {
	for first := range nodeCount {
		for second := range nodeCount {
			if first != second {
				order := [nodeCount]int{first, second, 3 - first - second}
				if respectsEdges(mask, order) {
					return order, true
				}
			}
		}
	}
	return [nodeCount]int{}, false
}

func verifyWitness(mask uint8, model []bool) error {
	if len(model) != variables {
		return fmt.Errorf("invalid SAT witness length %d", len(model))
	}
	var order [nodeCount]int
	for position := range order {
		assigned := -1
		for node := range nodeCount {
			if model[node*nodeCount+position] {
				if assigned >= 0 {
					return fmt.Errorf("invalid SAT witness: two nodes in position %d", position)
				}
				assigned = node
			}
		}
		order[position] = assigned
	}
	if !respectsEdges(mask, order) {
		return fmt.Errorf("invalid SAT witness: %v is not a legal order for %06b", order, mask)
	}
	return nil
}
